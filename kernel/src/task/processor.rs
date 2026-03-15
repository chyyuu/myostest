//! 处理器（Processor）- 管理当前 CPU 上运行的任务
use super::context::TaskContext;
use super::manager::fetch_task;
use super::switch::__switch;
use super::task::{TaskControlBlock, TaskStatus};
use crate::trap::TrapContext;
use alloc::sync::Arc;
use spin::{Lazy, Mutex};

/// 处理器状态
pub struct Processor {
    /// 当前正在 CPU 上运行的任务
    current: Option<Arc<TaskControlBlock>>,
    /// idle 任务的上下文（没有任务可运行时的状态）
    idle_task_cx: TaskContext,
}

impl Processor {
    pub fn new() -> Self {
        Self { current: None, idle_task_cx: TaskContext::zero_init() }
    }

    fn get_idle_task_cx_ptr(&mut self) -> *mut TaskContext {
        &mut self.idle_task_cx as *mut _
    }

    pub fn take_current(&mut self) -> Option<Arc<TaskControlBlock>> {
        self.current.take()
    }

    pub fn current(&self) -> Option<Arc<TaskControlBlock>> {
        self.current.as_ref().map(Arc::clone)
    }
}

pub static PROCESSOR: Lazy<Mutex<Processor>> = Lazy::new(|| Mutex::new(Processor::new()));

/// 取出当前正在运行的任务（所有权转移）
pub fn take_current_task() -> Option<Arc<TaskControlBlock>> {
    PROCESSOR.lock().take_current()
}

/// 获取当前任务的引用
pub fn current_task() -> Option<Arc<TaskControlBlock>> {
    PROCESSOR.lock().current()
}

/// 获取当前用户进程的页表 token
pub fn current_user_token() -> usize {
    current_task().unwrap().inner_exclusive_access().get_user_token()
}

/// 获取当前进程的 TrapContext
pub fn current_trap_cx() -> &'static mut TrapContext {
    current_task().unwrap().inner_exclusive_access().get_trap_cx()
}

/// 主调度循环（永不返回）
///
/// idle 任务在此循环中不断尝试从就绪队列取任务执行。
/// 当没有任务时，CPU 空转；当有任务时，切换到该任务执行。
pub fn run_tasks() -> ! {
    // 加载 initproc
    super::add_initproc();
    loop {
        let mut processor = PROCESSOR.lock();
        if let Some(task) = fetch_task() {
            let idle_task_cx_ptr = processor.get_idle_task_cx_ptr();
            let mut task_inner = task.inner_exclusive_access();
            let next_task_cx_ptr = &task_inner.task_cx as *const TaskContext;
            task_inner.task_status = TaskStatus::Running;
            drop(task_inner);
            processor.current = Some(task);
            drop(processor);
            unsafe {
                // 从 idle 任务切换到下一个任务
                __switch(idle_task_cx_ptr, next_task_cx_ptr);
            }
        } else {
            drop(processor);
        }
    }
}

/// 触发调度（让出当前任务，切换到 idle 循环）
pub fn schedule(switched_task_cx_ptr: *mut TaskContext) {
    let mut processor = PROCESSOR.lock();
    let idle_task_cx_ptr = processor.get_idle_task_cx_ptr();
    drop(processor);
    unsafe {
        // 从当前任务切换回 idle
        __switch(switched_task_cx_ptr, idle_task_cx_ptr);
    }
}
