//! OpenSBI 接口封装
//!
//! RISC-V 的 SBI（Supervisor Binary Interface）是运行在 M 模式下的固件接口。
//! 内核运行在 S 模式，通过 `ecall` 指令陷入 SBI，由 OpenSBI 完成底层硬件操作。
//!
//! QEMU virt 机器启动时，`-bios default` 参数会自动加载 OpenSBI 到 0x80000000。
//! OpenSBI 完成硬件初始化后，跳转到内核入口点 0x80200000。

/// SBI 调用编号（Function ID）
/// 参考：https://github.com/riscv-non-isa/riscv-sbi-doc
mod sbi_call_id {
    /// Legacy 扩展：向控制台输出一个字符（用于串口调试输出）
    pub const SBI_CONSOLE_PUTCHAR: usize = 0x01;
    /// Legacy 扩展：从控制台读取一个字符（用于串口输入）
    pub const SBI_CONSOLE_GETCHAR: usize = 0x02;
    /// Legacy 扩展：设置下一次时钟中断的触发时间
    pub const SBI_SET_TIMER: usize = 0x00;
    /// Legacy 扩展：关机/重置系统
    pub const SBI_SHUTDOWN: usize = 0x08;
}

/// 执行 SBI 调用的底层汇编封装
///
/// RISC-V SBI 调用约定：
/// - a7 寄存器存放扩展 ID（Extension ID）
/// - a6 寄存器存放函数 ID（对于 Legacy 扩展，a7 就是函数 ID）
/// - a0~a5 为参数寄存器
/// - 返回值在 a0 中
///
/// # 参数
/// - `eid`: SBI 扩展 ID（Legacy 扩展中 eid 即为函数调用号）
/// - `arg0`, `arg1`, `arg2`: 调用参数
#[inline(always)]
fn sbi_call(eid: usize, arg0: usize, arg1: usize, arg2: usize) -> usize {
    let ret;
    unsafe {
        core::arch::asm!(
            "ecall",
            // a7 = 扩展ID（SBI 规范要求）
            inlateout("a0") arg0 => ret,
            in("a1") arg1,
            in("a2") arg2,
            in("a7") eid,
        );
    }
    ret
}

/// 向串口（控制台）输出单个字符
///
/// 这是内核最基础的输出手段。在没有完整驱动之前，所有调试信息都通过此函数输出。
/// 底层调用 OpenSBI 的 `console_putchar`，最终写入 QEMU 模拟的 UART 设备。
pub fn console_putchar(c: usize) {
    sbi_call(sbi_call_id::SBI_CONSOLE_PUTCHAR, c, 0, 0);
}

/// 从串口读取单个字符
///
/// 如果没有可读字符，返回 -1（即 usize::MAX）。
/// 用于实现简单的交互式 shell。
pub fn console_getchar() -> usize {
    sbi_call(sbi_call_id::SBI_CONSOLE_GETCHAR, 0, 0, 0)
}

/// 设置下一次时钟中断的触发时间
///
/// RISC-V 的时钟中断由机器模式（M 模式）的 `mtime` 计数器驱动。
/// 当 `mtime >= mtimecmp` 时，触发时钟中断。
/// 内核通过 SBI 设置 `mtimecmp`，从而控制时钟中断频率。
///
/// # 参数
/// - `timer`: 下次触发时钟中断时的 `mtime` 值
pub fn set_timer(timer: u64) {
    // 在 64 位系统上，直接传 u64 值
    sbi_call(sbi_call_id::SBI_SET_TIMER, timer as usize, 0, 0);
}

/// 关闭系统（通知 SBI 执行 shutdown）
///
/// 测试结束后调用此函数，QEMU 会退出。
pub fn shutdown() -> ! {
    sbi_call(sbi_call_id::SBI_SHUTDOWN, 0, 0, 0);
    unreachable!("SBI shutdown should never return")
}
