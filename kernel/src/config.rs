//! 内核全局配置常量
//!
//! 集中管理所有地址常量和大小参数，方便修改和阅读。
//! 这些值与 QEMU virt 机器的硬件规格和链接脚本保持一致。

// =========================================================
// 物理内存布局（QEMU virt 机器）
// =========================================================

/// DRAM 物理起始地址
/// QEMU virt 机器的内存从此地址开始
pub const MEMORY_START: usize = 0x8000_0000;

/// OpenSBI 固件大小（2 MB），占用 0x80000000 - 0x801FFFFF
/// 内核必须从 0x80200000 开始加载，避免覆盖 SBI
pub const SBI_SIZE: usize = 0x0020_0000;

/// 内核加载地址（物理地址），与链接脚本 BASE_ADDRESS 一致
pub const KERNEL_BASE: usize = MEMORY_START + SBI_SIZE; // 0x80200000

/// 物理内存总大小：128 MB
/// 调整此值可以控制内核可见的物理内存范围
pub const MEMORY_SIZE: usize = 128 * 1024 * 1024; // 128 MB

/// 物理内存结束地址
pub const MEMORY_END: usize = MEMORY_START + MEMORY_SIZE; // 0x88000000

// =========================================================
// 内核堆配置
// =========================================================

/// 内核堆大小：8 MB
/// 用于 Vec、Box、Arc 等 Rust 集合类型的动态内存分配
pub const KERNEL_HEAP_SIZE: usize = 8 * 1024 * 1024; // 8 MB

// =========================================================
// 页表与内存管理配置
// =========================================================

/// 内存页大小：4 KB（RISC-V Sv39 标准页大小）
pub const PAGE_SIZE: usize = 4096;

/// 页大小的位偏移（log2(4096) = 12）
pub const PAGE_SIZE_BITS: usize = 12;

/// Sv39 页号位数（物理页号和虚拟页号均为 44 位，但寻址范围不同）
pub const PA_WIDTH_SV39: usize = 56; // 物理地址 56 位
pub const VA_WIDTH_SV39: usize = 39; // 虚拟地址 39 位
pub const PPN_WIDTH_SV39: usize = PA_WIDTH_SV39 - PAGE_SIZE_BITS; // 44 位物理页号
pub const VPN_WIDTH_SV39: usize = VA_WIDTH_SV39 - PAGE_SIZE_BITS; // 27 位虚拟页号

// =========================================================
// 用户地址空间配置
// =========================================================

/// 用户栈大小：8 KB（每个用户进程的栈空间）
pub const USER_STACK_SIZE: usize = 4096 * 2; // 8 KB

/// 内核栈大小：16 KB（每个进程在内核态的栈）
pub const KERNEL_STACK_SIZE: usize = 4096 * 4; // 16 KB

/// 用户地址空间的栈顶（用户栈从此地址向下增长）
/// 放在低 2 GB 的最高处，与内核地址空间严格隔离
pub const USER_STACK_TOP: usize = TRAMPOLINE;

/// Trampoline 页的虚拟地址（用户和内核地址空间共享此页）
/// 放在 39 位虚拟地址空间的最高一页
/// __alltraps 和 __restore 汇编代码放在此页，在用户态切换时使用
pub const TRAMPOLINE: usize = usize::MAX - PAGE_SIZE + 1;

/// TrapContext 页的虚拟地址（紧邻 Trampoline 下方）
/// 每个用户进程在自己地址空间的这个位置保存陷阱上下文
pub const TRAP_CONTEXT: usize = TRAMPOLINE - PAGE_SIZE;

// =========================================================
// 时钟中断配置
// =========================================================

/// QEMU virt 机器的时钟频率：10 MHz（每秒计数 10,000,000 次）
pub const CLOCK_FREQ: usize = 10_000_000;

/// 每个时间片的时钟周期数（10 ms 的时间片）
/// CLOCK_FREQ / 100 = 100,000 次计数 ≈ 10 ms
pub const TICKS_PER_SEC: usize = 100;

// =========================================================
// virtio-blk 配置
// =========================================================

/// virtio-mmio 设备的基地址（QEMU virt 机器固定布局）
/// 8 个 virtio 设备槽，从 0x10001000 到 0x10008000，步长 0x1000
pub const VIRTIO0: usize = 0x1000_1000;

/// 计算第 app_id 个进程的内核栈位置
pub fn kernel_stack_position(app_id: usize) -> (usize, usize) {
    let top = TRAMPOLINE - app_id * (KERNEL_STACK_SIZE + PAGE_SIZE);
    let bottom = top - KERNEL_STACK_SIZE;
    (bottom, top)
}
