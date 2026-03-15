# RISC-V 教学操作系统内核 — 架构设计文档

---

## 1. 系统概述

本内核是一个运行在 RISC-V 64 位处理器（QEMU virt 机器）上的教学级操作系统，用 Rust 语言实现。它展示了现代操作系统内核的核心机制：

- **硬件抽象**：通过 OpenSBI 固件与硬件交互
- **内存虚拟化**：Sv39 三级页表，每个进程独立的虚拟地址空间
- **进程隔离**：用户态与内核态的权限分离
- **文件系统**：基于 virtio-blk 虚拟存储设备的简单文件系统

---

## 2. 项目结构

```
myostest/
├── kernel/               # RISC-V 内核（目标：riscv64gc-unknown-none-elf）
│   ├── src/
│   │   ├── main.rs       # rust_main：内核初始化入口
│   │   ├── entry.S       # 汇编启动代码（设置栈，跳转到 rust_main）
│   │   ├── lang_items.rs # panic handler
│   │   ├── config.rs     # 全局常量（地址布局、大小参数）
│   │   ├── console.rs    # print!/println! 宏
│   │   ├── sbi.rs        # OpenSBI ecall 封装
│   │   ├── timer.rs      # 时钟中断管理
│   │   ├── mm/           # 内存管理子系统
│   │   ├── trap/         # 中断/异常处理子系统
│   │   ├── task/         # 进程管理子系统
│   │   ├── syscall/      # 系统调用层
│   │   ├── fs/           # 文件系统子系统
│   │   └── drivers/      # 设备驱动（virtio-blk）
│   ├── linker.ld         # 内核链接脚本
│   └── Cargo.toml
│
├── user/                 # 用户程序（目标：riscv64gc-unknown-none-elf）
│   ├── src/
│   │   ├── lib.rs        # 用户库（_start, ecall, println!）
│   │   ├── syscall.rs    # 系统调用封装
│   │   └── bin/          # 用户程序
│   │       ├── hello.rs
│   │       ├── shell.rs
│   │       ├── test_basic.rs
│   │       ├── test_process.rs
│   │       └── test_fs.rs
│   └── Cargo.toml
│
├── mkfs/                 # 宿主机工具（目标：x86_64-unknown-linux-gnu）
│   └── src/main.rs       # 生成 disk.img
│
├── docs/                 # 文档
├── Makefile              # 构建系统
└── Cargo.toml            # 工作空间配置
```

---

## 3. 内存布局

### 3.1 物理内存布局（QEMU virt 机器）

```
物理地址
0x80000000 ─── OpenSBI 固件（2MB）
0x80200000 ─── 内核代码段（.text）
             │  内核只读数据段（.rodata）
             │  内核数据段（.data）
             │  内核 BSS 段（.bss，含 8MB 内核堆 HEAP_SPACE）
ekernel    ─── 物理帧分配器管理范围起始
             │  空闲物理帧池（frame allocator）
             │  用于：用户页表、用户数据、内核栈、DMA 缓冲区
0x88000000 ─── 物理内存结束（128MB 总内存）

设备 MMIO：
0x10001000 ─── virtio-blk MMIO 寄存器（由内核恒等映射）
```

### 3.2 内核虚拟地址空间（KERNEL_SPACE）

内核使用**恒等映射**（Identical Mapping）：虚拟地址 = 物理地址。
好处：切换到内核页表后，可直接用原物理地址访问任何内核数据。

```
虚拟地址（高位地址）：
TRAMPOLINE                  ← Trampoline 物理页（__alltraps/__restore 代码）
TRAMPOLINE - pid=0 * stride ← 进程 0 内核栈（4 页 = 16KB）
                            ← 保护页（未映射，访问触发 page fault）
TRAMPOLINE - pid=1 * stride ← 进程 1 内核栈
                            ← 保护页
...

虚拟地址（低位，恒等映射区）：
0x1000_1000                 ← virtio-blk MMIO（R/W）
0x80200000 ~ ekernel        ← 内核代码/数据（.text: R/X, .rodata: R, .data/.bss: R/W）
ekernel ~ 0x88000000        ← 物理帧池（R/W）
```

### 3.3 用户虚拟地址空间

每个用户进程有独立的页表（Sv39 三级），由 `MemorySet::from_elf()` 构建：

```
虚拟地址（高位）：
TRAMPOLINE                  ← Trampoline 页（与内核共享同一物理帧）
TRAP_CONTEXT = TRAMPOLINE-PAGE_SIZE  ← TrapContext 页（每进程独立物理帧）
...（未映射）...
user_stack_top              ← 用户栈顶（向下增长，8KB = 2页）
user_stack_bottom           ← 用户栈底
guard_page                  ← 保护页（未映射）
max_end_vpn                 ← ELF 各段最高地址

虚拟地址（低位）：
0x10000 ~ 0x10000+filesz(text)  ← ELF 代码段（R/X/U）
0x12000 ~ ...                   ← ELF 只读数据段（R/U）
0x13000 ~ ...                   ← ELF 数据+BSS 段（R/W/U）
```

### 3.4 Trampoline 机制

Trampoline 是用户和内核**共享同一物理页**的特殊映射：

```
用户页表：TRAMPOLINE_VA → trampoline_PA（只读+可执行，无 U 位）
内核页表：TRAMPOLINE_VA → trampoline_PA（只读+可执行）
```

用途：在 trap 入口（`__alltraps`）中，CPU 从用户 satp 切换到内核 satp 之前，必须能访问切换代码本身。由于 Trampoline 在两个地址空间的**相同虚拟地址**都有映射，切换 satp 不会导致取指失败。

---

## 4. 子系统设计

### 4.1 内存管理（mm/）

```
mm/
├── address.rs       PhysAddr, VirtAddr, PhysPageNum, VirtPageNum 类型
├── page_table.rs    PageTable（Sv39 三级页表），PageTableEntry
├── frame_allocator.rs  StackFrameAllocator（栈式物理帧分配器），FrameTracker（RAII）
├── heap_allocator.rs   buddy_system_allocator 内核堆
├── memory_set.rs    MemorySet（地址空间），MapArea（映射区域）
└── user_buffer.rs   UserBuffer（用户/内核数据传递）
```

**关键数据结构**：

```rust
pub struct MemorySet {
    page_table: PageTable,   // 根页表 + 所有中间节点帧
    areas: Vec<MapArea>,     // 所有映射区域
}

pub struct MapArea {
    vpn_range: VPNRange,               // 虚拟页号范围
    data_frames: BTreeMap<VPN, FrameTracker>, // Framed 映射时的物理帧（RAII）
    map_type: MapType,     // Identical（恒等） 或 Framed（独立帧）
    map_perm: MapPermission,  // R/W/X/U 权限
}
```

**页表三级结构（Sv39）**：
```
satp.PPN → 根页表（512 个 PTE）
           PTE.PPN → 一级页表（512 个 PTE）
                     PTE.PPN → 零级页表（512 个 PTE）
                               PTE.PPN → 实际物理帧（4KB）
```

### 4.2 中断处理（trap/）

```
trap/
├── trap.S         __alltraps（保存上下文）/__restore（恢复上下文）
├── context.rs     TrapContext 结构体（37 个字段）
└── mod.rs         trap_handler（Rust 分发），trap_return
```

**TrapContext 布局**（保存在用户虚拟地址空间的 TRAP_CONTEXT 页）：
```
偏移  0 * 8 ~ 31 * 8  : x0 ~ x31（32 个通用寄存器）
偏移 32 * 8            : sstatus
偏移 33 * 8            : sepc（返回 PC）
偏移 34 * 8            : kernel_satp（内核页表 token）
偏移 35 * 8            : kernel_sp（内核栈指针）
偏移 36 * 8            : trap_handler（Rust 函数地址）
```

**trap 分发（trap_handler）**：
```
UserEnvCall(ecall)  → syscall() → sys_read/write/fork/exec/exit/waitpid/...
StoreFault/PageFault → 杀进程（-2）
IllegalInstruction   → 杀进程（-3）
SupervisorTimer      → set_next_trigger + suspend_current_and_run_next（调度）
```

### 4.3 virtio-blk 驱动（drivers/）

使用 `virtio-drivers` crate（版本 0.7.5），通过 MMIO 与 QEMU virtio-blk 设备通信。

**关键设计：DMA 缓冲区管理**

virtio 驱动通过 `Hal` trait 请求操作系统提供 DMA 物理地址。核心实现：

```rust
unsafe impl Hal for VirtioHal {
    fn dma_alloc(pages, direction) -> (PhysAddr, NonNull<u8>) {
        // 分配连续物理帧，将物理地址作为虚拟地址返回（恒等映射）
    }
    unsafe fn share(buffer: NonNull<[u8]>, direction) -> VirtioPhysAddr {
        // 将 VA 翻译为 PA（通过内核页表软件查询）
        // 必须软件查表，因为内核栈是帧映射（VA≠PA）
    }
}
```

**扇区 vs 逻辑块**：
- virtio-blk 以 512 字节扇区为单位
- SimpleFS 使用 4KB 逻辑块
- `read_block(block_id)` 内部拆分为 8 次 `read_blocks` 调用

**DMA 缓冲区关键约束（已修复的 Bug）**：

DMA 传输使用物理地址。若缓冲区跨越物理页边界（两个非连续物理帧），设备会把数据写到连续的物理地址处——其中"页边界之后"的地址不属于第二个物理帧，数据丢失。

**解决方案**：为每次 `read_block`/`write_block` 分配一个完整的 4KB 恒等映射物理帧作为 DMA 中间缓冲区（VA=PA，page-aligned，无跨页问题）：

```rust
fn read_block(&self, block_id: usize, buf: &mut [u8]) {
    let dma_frame = frame_alloc().unwrap();      // 4KB 物理帧，VA=PA
    let dma_va = dma_frame.ppn.0 << 12;
    // DMA 读取到 dma_frame（不跨物理页）
    for i in 0..8 { read_blocks(start + i, &mut dma_buf[i*512..(i+1)*512]); }
    // CPU 拷贝到目标（普通内存访问，TLB 正确）
    buf.copy_from_slice(&dma_buf);
}
```

### 4.4 文件系统（fs/）

实现了名为 **SimpleFS** 的简单平坦文件系统。

```
fs/
├── layout.rs    磁盘布局常量和数据结构（SuperBlock, DiskInode）
├── bitmap.rs    位图（分配/释放 inode 编号和数据块编号）
├── inode.rs     SimpleFS（读inode/读数据块）+ 全局 FS 实例
├── vfs.rs       OSInode（内核 VFS 层，实现 File trait）
├── stdio.rs     Stdin/Stdout（控制台 I/O）
└── mod.rs       BlockDevice trait, File trait, OpenFlags
```

**磁盘布局**（每块 4KB）：
```
块号 | 内容
-----|------
  0  | SuperBlock（magic, 总块数, 各区域大小）
  1  | Inode 位图（最多 512*8=4096 个 inode）
 2.. | Inode 区域（每 DiskInode 80 字节，每块 51 个）
  X  | 数据块位图（最多 4096 个数据块）
X+1..| 数据块区域（文件内容）
```

**DiskInode 结构**（80 字节）：
```rust
pub struct DiskInode {
    size: u32,                          // 文件大小
    direct: [u32; 12],                  // 直接块指针（最多 12*4KB=48KB）
    name: [u8; 27],                     // 文件名
    valid: u8,                          // 1=有效
}
```

**INVALID_BLOCK = u32::MAX** 作为哨兵值，区分"未分配"和"已分配块 0"。

**mkfs 工具**：在宿主机（x86_64）上运行，将用户程序 ELF 文件写入 disk.img，被 QEMU 以 virtio-blk 形式暴露给内核。

### 4.5 进程管理（task/）

```
task/
├── task.rs      TaskControlBlock（TCB），PidHandle，KernelStack
├── context.rs   TaskContext（callee-saved 寄存器，用于 __switch）
├── switch.S     __switch 汇编（上下文切换）
├── manager.rs   TaskManager（全局任务队列，Round-Robin）
├── processor.rs Processor（当前 CPU 正在运行的任务）
└── mod.rs       add_initproc, suspend/exit/schedule 等接口
```

**TCB 结构**：

```rust
pub struct TaskControlBlock {
    pid: PidHandle,             // 不可变：PID（RAII，Drop 时回收）
    kernel_stack: KernelStack,  // 不可变：内核栈（Drop 时从 KERNEL_SPACE 移除）
    inner: Mutex<TaskControlBlockInner>,  // 可变状态
}

pub struct TaskControlBlockInner {
    trap_cx_ppn: PhysPageNum,   // TrapContext 的物理帧号
    task_cx: TaskContext,       // 内核上下文（__switch 使用）
    task_status: TaskStatus,    // Ready / Running / Zombie
    memory_set: MemorySet,      // 用户地址空间
    parent: Option<Weak<TCB>>, // 父进程弱引用
    children: Vec<Arc<TCB>>,   // 子进程列表
    exit_code: i32,
    fd_table: Vec<Option<Arc<dyn File>>>,  // 文件描述符表
}
```

**进程生命周期**：

```
new(elf_data)           ←── from_elf（加载 ELF，建立地址空间）
    ↓
add_task → Ready
    ↓（调度器选中）
Running
    ↓（sys_yield 或时钟中断）
suspend_current → Ready   ←── back to queue
    ↓（sys_exit）
exit_current → Zombie     ←── memory_set.recycle_data_pages()
    ↓（父进程 waitpid）
Arc<TCB> dropped          ←── PID/KernelStack 释放
```

**fork 实现**：
1. `MemorySet::from_existed_user`：复制父进程所有映射区域（每页单独分配新帧，复制数据）
2. `KernelStack::new`：分配新内核栈，在 KERNEL_SPACE 中映射
3. 子进程 TrapContext 中 `kernel_sp` 更新为新内核栈顶

**exec 实现**：
1. `MemorySet::from_elf(elf_data)`：创建新地址空间
2. `inner.memory_set = new_memory_set`：原地址空间 Drop（自动释放所有物理帧）
3. 重新设置 TrapContext（新入口、新 SP）

### 4.6 系统调用层（syscall/）

```
syscall/
├── mod.rs     dispatch（根据 a7 系统调用号分发）
├── fs.rs      sys_read, sys_write, sys_open, sys_close
└── process.rs sys_fork, sys_exec, sys_exit, sys_waitpid, sys_yield, sys_getpid, sys_get_time
```

**系统调用表**：

| 编号 | 名称 | 功能 |
|------|------|------|
| 1 | sys_write | 写文件（fd, buf, len）|
| 3 | sys_read | 读文件（fd, buf, len）|
| 17 | sys_getcwd | （未实现）|
| 56 | sys_openat | 打开文件 |
| 57 | sys_close | 关闭文件 |
| 124 | sys_yield | 让出 CPU |
| 169 | sys_gettimeofday | 获取时间 |
| 172 | sys_getpid | 获取 PID |
| 220 | sys_clone（fork）| 创建子进程 |
| 221 | sys_execve | 执行 ELF 程序 |
| 93 | sys_exit | 进程退出 |
| 260 | sys_wait4 | 等待子进程 |

---

## 5. 用户态库设计（user/）

用户程序以独立的 ELF 二进制文件存储在 disk.img 中，由内核通过 `exec` 系统调用加载。

**用户程序启动流程**：
```
内核 exec → 设置 TrapContext（sepc = ELF 入口，sp = 用户栈顶）
    → __restore → sret → 用户态
    → _start（entry.S/lib.rs）
    → init_heap（初始化用户堆，使用 buddy_system_allocator）
    → main()
    → sys_exit(return_code)
```

**用户库提供的接口**（`user/src/lib.rs`）：

```rust
// 系统调用封装
pub fn sys_read(fd: usize, buf: &mut [u8]) -> isize;
pub fn sys_write(fd: usize, buf: &[u8]) -> isize;
pub fn sys_open(path: &str, flags: u32) -> isize;
pub fn sys_fork() -> isize;
pub fn sys_exec(path: &str) -> isize;
pub fn sys_exit(exit_code: i32) -> !;
pub fn sys_waitpid(pid: isize, exit_code: *mut i32) -> isize;
pub fn sys_yield() -> isize;
pub fn sys_getpid() -> isize;
pub fn sys_get_time() -> isize;

// println! 宏通过 sys_write(fd=1, ...) 输出到 stdout
```

---

## 6. 启动流程总结

```
QEMU 上电
    → OpenSBI（M 模式，提供 SBI 接口）
    → entry.S：设置 sp，跳转到 rust_main
    → rust_main：
        1. 初始化内核堆（buddy_system_allocator）
        2. 初始化物理帧分配器（StackFrameAllocator）
        3. 初始化内核地址空间（KERNEL_SPACE），激活页表
        4. 初始化 trap 处理（设置 stvec）
        5. 初始化 virtio-blk 驱动
        6. 初始化文件系统（挂载 SimpleFS）
        7. 初始化 initproc（从 disk.img 读取 shell ELF，创建 pid=0 进程）
        8. run_tasks()：进入调度循环
    → 调度器运行 shell（pid=0）
    → shell 等待用户输入
    → 用户输入 "test_basic"
    → shell fork（pid=1）→ exec("test_basic")
    → test_basic 运行，执行系统调用测试
    → 测试通过，sys_exit(0)
    → shell waitpid 收尸，继续等待
```

---

## 7. 核心 Crate 依赖

| Crate | 版本 | 用途 |
|-------|------|------|
| `riscv` | 0.11 | RISC-V CSR 访问（sstatus, satp 等）|
| `bitflags` | 2.x | 页表标志位定义 |
| `buddy_system_allocator` | 0.x | 内核堆和用户堆分配器 |
| `virtio-drivers` | 0.7.5 | virtio-blk 协议实现 |
| `xmas-elf` | 0.9 | ELF 文件解析（exec 系统调用） |
| `spin` | 0.9 | 自旋锁（Mutex、Lazy） |
