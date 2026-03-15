//! 内核主入口
//!
//! `rust_main` 是 Rust 内核的 C 函数风格入口点，由汇编 `entry.S` 中的 `_start` 调用。
//! 这里按序初始化各个子系统，类似 Linux 内核的 `start_kernel`。

// 不链接 Rust 标准库（std），因为裸机环境没有操作系统支持
#![no_std]
// 不使用标准的 main 函数入口（我们自定义了 _start → rust_main 的启动流程）
#![no_main]
// 启用 Rust nightly 特性
#![feature(alloc_error_handler)]

// =========================================================
// 外部依赖引入
// =========================================================

/// 引入 alloc crate，提供 Vec、Box、Arc 等堆分配集合类型
/// 需要我们自己实现 GlobalAllocator（在 mm::heap_allocator 中完成）
extern crate alloc;

// =========================================================
// 子模块声明
// =========================================================

/// 汇编入口代码（entry.S 通过 global_asm! 宏嵌入）
core::arch::global_asm!(include_str!("entry.S"));

#[macro_use]
pub mod console;    // 串口输出（print!/println!）
pub mod config;     // 全局常量配置
pub mod lang_items; // panic 处理
pub mod sbi;        // OpenSBI 接口
pub mod timer;      // 时钟中断管理
pub mod trap;       // 中断/异常处理
pub mod mm;         // 内存管理子系统
pub mod drivers;    // 设备驱动（virtio-blk）
pub mod fs;         // 文件系统
pub mod task;       // 进程/任务管理
pub mod syscall;    // 系统调用接口

// =========================================================
// 内核主函数
// =========================================================

/// 内核 Rust 入口点
///
/// 由 entry.S 中的 `_start` 跳转进入，此时：
/// - sp 已指向有效的启动栈
/// - 处于 S 模式（Supervisor Mode）
/// - MMU 尚未开启（物理地址 = 虚拟地址）
///
/// 初始化顺序的重要性：
/// 1. 控制台最先：需要输出来调试后续步骤
/// 2. 堆分配器：Vec/Box 等在后续初始化中大量使用
/// 3. 帧分配器：管理物理页，页表需要它
/// 4. 内核地址空间：建立虚拟内存映射，之后可安全访问高地址
/// 5. trap：开启中断处理，使系统调用和时钟可用
/// 6. 时钟：驱动进程调度
/// 7. 驱动：初始化 virtio-blk 磁盘设备
/// 8. 文件系统：挂载磁盘文件系统
/// 9. 任务管理：加载并运行第一个用户进程
#[no_mangle]
pub fn rust_main() -> ! {
    // 第一步：初始化控制台（此后 println! 可用）
    println!("===============================================");
    println!(" Hello, RISC-V OS!");
    println!(" 教学级操作系统内核启动中...");
    println!("===============================================");

    // 第二步：初始化内存管理子系统
    mm::init();
    println!("[kernel] 内存管理子系统初始化完成");

    // 第三步：初始化中断/异常处理
    trap::init();
    // 开启时钟中断
    trap::enable_timer_interrupt();
    timer::set_next_trigger();
    println!("[kernel] 中断处理子系统初始化完成");

    // 第四步：初始化块设备驱动
    drivers::init();
    println!("[kernel] virtio-blk 驱动初始化完成");

    // 第五步：挂载文件系统
    fs::init();
    println!("[kernel] 文件系统初始化完成");

    // 第六步：启动任务调度器，加载第一个用户进程
    println!("[kernel] 启动用户进程...");
    task::run_tasks();

    // run_tasks 不会返回（进入调度循环）
    unreachable!("rust_main should never return after run_tasks");
}
