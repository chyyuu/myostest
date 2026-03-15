//! 任务控制块（TCB, Task Control Block）
//!
//! TCB 是内核中表示一个进程的核心数据结构，包含进程的所有状态信息。
//! 类比 Linux 内核中的 `task_struct`。
//!
//! TCB 结构设计：
//! - 外层 TaskControlBlock：包含不可变的 PID 和内核栈
//! - 内层 TaskControlBlockInner（由 Mutex 保护）：包含可变的运行状态

use super::context::TaskContext;
use crate::config::{KERNEL_STACK_SIZE, PAGE_SIZE, TRAP_CONTEXT, kernel_stack_position};
use crate::fs::{File, OpenFlags, Stdin, Stdout};
use crate::mm::memory_set::{MemorySet, KERNEL_SPACE, MapPermission};
use crate::mm::{PhysPageNum, VirtAddr, translated_refmut};
use crate::trap::{TrapContext, trap_handler};
use alloc::sync::{Arc, Weak};
use alloc::vec;
use alloc::vec::Vec;
use spin::Mutex;

/// 进程 ID（全局唯一）
pub struct PidHandle(pub usize);

/// 全局 PID 分配器
static PID_ALLOCATOR: Mutex<PidAllocator> = Mutex::new(PidAllocator { current: 0, recycled: Vec::new() });

struct PidAllocator { current: usize, recycled: Vec<usize> }
impl PidAllocator {
    fn alloc(&mut self) -> PidHandle {
        if let Some(pid) = self.recycled.pop() { PidHandle(pid) }
        else { let pid = self.current; self.current += 1; PidHandle(pid) }
    }
    fn dealloc(&mut self, pid: usize) { self.recycled.push(pid); }
}

impl Drop for PidHandle {
    fn drop(&mut self) { PID_ALLOCATOR.lock().dealloc(self.0); }
}

pub fn pid_alloc() -> PidHandle { PID_ALLOCATOR.lock().alloc() }

/// 内核栈（每个进程独享）
pub struct KernelStack { pub pid: usize }

impl KernelStack {
    pub fn new(pid: &PidHandle) -> Self {
        let pid = pid.0;
        let (bottom, top) = kernel_stack_position(pid);
        KERNEL_SPACE.lock().insert_framed_area(
            bottom.into(), top.into(),
            MapPermission::R | MapPermission::W,
        );
        Self { pid }
    }

    pub fn get_top(&self) -> usize {
        let (_, top) = kernel_stack_position(self.pid);
        top
    }

    /// 将数据压入内核栈顶（用于初始化 TrapContext）
    pub fn push_on_top<T>(&self, value: T) -> *mut T
    where T: Sized
    {
        let kernel_stack_top = self.get_top();
        let ptr_mut = (kernel_stack_top - core::mem::size_of::<T>()) as *mut T;
        unsafe { *ptr_mut = value; }
        ptr_mut
    }
}

impl Drop for KernelStack {
    fn drop(&mut self) {
        let (bottom, _) = kernel_stack_position(self.pid);
        let bottom_va: VirtAddr = bottom.into();
        KERNEL_SPACE.lock().remove_area_with_start_vpn(bottom_va.floor());
    }
}

/// 进程状态
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum TaskStatus {
    /// 就绪：可以被调度
    Ready,
    /// 运行中：正在 CPU 上执行
    Running,
    /// 僵尸：已退出但父进程还未调用 waitpid
    Zombie,
}

/// TCB 的可变内部状态
pub struct TaskControlBlockInner {
    /// TrapContext 的物理页号（陷阱上下文存储在用户地址空间）
    pub trap_cx_ppn: PhysPageNum,
    /// 用户地址空间的基础大小（不含用户栈）
    pub base_size: usize,
    /// 任务上下文（保存内核态 callee-saved 寄存器，用于 __switch）
    pub task_cx: TaskContext,
    /// 当前状态
    pub task_status: TaskStatus,
    /// 进程的地址空间
    pub memory_set: MemorySet,
    /// 父进程的弱引用（避免循环引用导致内存泄漏）
    pub parent: Option<Weak<TaskControlBlock>>,
    /// 子进程列表
    pub children: Vec<Arc<TaskControlBlock>>,
    /// 退出码（exit 系统调用设置）
    pub exit_code: i32,
    /// 文件描述符表（fd → 文件对象）
    pub fd_table: Vec<Option<Arc<dyn File + Send + Sync>>>,
}

impl TaskControlBlockInner {
    pub fn get_trap_cx(&self) -> &'static mut TrapContext {
        self.trap_cx_ppn.get_mut()
    }
    pub fn get_user_token(&self) -> usize {
        self.memory_set.token()
    }
    pub fn is_zombie(&self) -> bool {
        self.task_status == TaskStatus::Zombie
    }
    /// 分配一个空闲的文件描述符
    pub fn alloc_fd(&mut self) -> usize {
        if let Some(fd) = (0..self.fd_table.len()).find(|fd| self.fd_table[*fd].is_none()) {
            fd
        } else {
            self.fd_table.push(None);
            self.fd_table.len() - 1
        }
    }
}

/// 任务控制块（进程的核心描述符）
pub struct TaskControlBlock {
    /// 进程 ID（不可变）
    pub pid: PidHandle,
    /// 内核栈（不可变）
    pub kernel_stack: KernelStack,
    /// 可变内部状态（由 Mutex 保护）
    inner: Mutex<TaskControlBlockInner>,
}

impl TaskControlBlock {
    pub fn inner_exclusive_access(&self) -> spin::MutexGuard<TaskControlBlockInner> {
        self.inner.lock()
    }

    /// 创建新进程（从 ELF 数据）
    pub fn new(elf_data: &[u8]) -> Self {
        // 从 ELF 创建用户地址空间
        let (memory_set, user_sp, entry_point) = MemorySet::from_elf(elf_data);
        let trap_cx_ppn = memory_set.translate(VirtAddr::from(TRAP_CONTEXT).floor()).unwrap().ppn();

        // 分配 PID 和内核栈
        let pid_handle = pid_alloc();
        let kernel_stack = KernelStack::new(&pid_handle);
        let kernel_stack_top = kernel_stack.get_top();

        let tcb = Self {
            pid: pid_handle,
            kernel_stack,
            inner: Mutex::new(TaskControlBlockInner {
                trap_cx_ppn,
                base_size: user_sp,
                task_cx: TaskContext::goto_trap_return(kernel_stack_top),
                task_status: TaskStatus::Ready,
                memory_set,
                parent: None,
                children: Vec::new(),
                exit_code: 0,
                fd_table: vec![
                    // fd=0: stdin
                    Some(Arc::new(Stdin)),
                    // fd=1: stdout
                    Some(Arc::new(Stdout)),
                    // fd=2: stderr（暂时也用 stdout）
                    Some(Arc::new(Stdout)),
                ],
            }),
        };

        // 初始化用户态 TrapContext
        let trap_cx = tcb.inner_exclusive_access().get_trap_cx();
        *trap_cx = TrapContext::app_init_context(
            entry_point,
            user_sp,
            KERNEL_SPACE.lock().token(),
            kernel_stack_top,
            trap_handler as usize,
        );

        tcb
    }

    /// fork：克隆当前进程
    pub fn fork(self: &Arc<Self>) -> Arc<Self> {
        let mut parent_inner = self.inner_exclusive_access();
        let memory_set = MemorySet::from_existed_user(&parent_inner.memory_set);
        let trap_cx_ppn = memory_set.translate(VirtAddr::from(TRAP_CONTEXT).floor()).unwrap().ppn();

        let pid_handle = pid_alloc();
        let kernel_stack = KernelStack::new(&pid_handle);
        let kernel_stack_top = kernel_stack.get_top();

        // 复制文件描述符表
        let mut new_fd_table = Vec::new();
        for fd in parent_inner.fd_table.iter() {
            new_fd_table.push(fd.clone());
        }

        let child = Arc::new(Self {
            pid: pid_handle,
            kernel_stack,
            inner: Mutex::new(TaskControlBlockInner {
                trap_cx_ppn,
                base_size: parent_inner.base_size,
                task_cx: TaskContext::goto_trap_return(kernel_stack_top),
                task_status: TaskStatus::Ready,
                memory_set,
                parent: Some(Arc::downgrade(self)),
                children: Vec::new(),
                exit_code: 0,
                fd_table: new_fd_table,
            }),
        });

        parent_inner.children.push(child.clone());

        // 子进程的 TrapContext：内核栈指针需要更新
        let trap_cx = child.inner_exclusive_access().get_trap_cx();
        trap_cx.kernel_sp = kernel_stack_top;

        child
    }

    /// exec：用新的 ELF 替换当前进程的地址空间
    pub fn exec(&self, elf_data: &[u8]) {
        let (memory_set, user_sp, entry_point) = MemorySet::from_elf(elf_data);
        let trap_cx_ppn = memory_set.translate(VirtAddr::from(TRAP_CONTEXT).floor()).unwrap().ppn();

        let mut inner = self.inner_exclusive_access();
        inner.memory_set = memory_set;
        inner.trap_cx_ppn = trap_cx_ppn;
        inner.base_size = user_sp;

        let trap_cx = inner.get_trap_cx();
        let kernel_satp = KERNEL_SPACE.lock().token();
        let kernel_sp = self.kernel_stack.get_top();
        *trap_cx = TrapContext::app_init_context(
            entry_point,
            user_sp,
            kernel_satp,
            kernel_sp,
            trap_handler as usize,
        );
    }

    pub fn getpid(&self) -> usize { self.pid.0 }
}
