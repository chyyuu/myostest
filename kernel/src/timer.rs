//! 时钟中断管理
//!
//! RISC-V 的时钟中断机制：
//! - M 模式维护一个自由运行的 `mtime` 计数器（硬件时钟）
//! - 当 `mtime >= mtimecmp` 时触发机器时钟中断
//! - OpenSBI 将机器时钟中断转发为 S 模式时钟中断（sti）
//! - 内核处理 sti 后，通过 SBI 重新设置 `mtimecmp`，实现周期性中断
//!
//! QEMU virt 机器时钟频率：10 MHz

use crate::config::{CLOCK_FREQ, TICKS_PER_SEC};
use crate::sbi::set_timer;
use riscv::register::time;

/// 读取当前的 `mtime` 计数器值
///
/// `time` CSR 是只读的，返回自系统启动以来的时钟周期数。
/// 在 QEMU 中，每纳秒约增加 10（10 MHz 时钟）。
pub fn get_time() -> usize {
    time::read()
}

/// 将 `mtime` 计数器值转换为毫秒数
pub fn get_time_ms() -> usize {
    time::read() / (CLOCK_FREQ / 1000)
}

/// 设置下一次时钟中断的触发点
///
/// 调用此函数后，大约 `1/TICKS_PER_SEC` 秒后会触发一次时钟中断。
/// 在每次时钟中断处理完毕后，必须重新调用此函数，否则只触发一次就停止。
///
/// 计算：下次触发时间 = 当前时间 + 时钟频率/每秒中断次数
///       = current_time + CLOCK_FREQ / TICKS_PER_SEC
///       = current_time + 10,000,000 / 100
///       = current_time + 100,000  (约 10 ms)
pub fn set_next_trigger() {
    set_timer((get_time() + CLOCK_FREQ / TICKS_PER_SEC) as u64);
}
