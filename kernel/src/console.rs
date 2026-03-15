//! 内核串口输出（控制台）
//!
//! 提供 `print!` 和 `println!` 宏，让内核代码可以像 Rust 标准库一样输出文本。
//! 底层通过 SBI 的 `console_putchar` 实现，每次输出一个字节。
//!
//! 设计考量：
//! - 不依赖任何动态内存分配
//! - 通过实现 `core::fmt::Write` trait 复用 Rust 的格式化基础设施
//! - 使用自旋锁保护全局状态（虽然目前单核不需要，但为多核预留）

use crate::sbi::console_putchar;
use core::fmt::{self, Write};
use spin::Mutex;

/// 控制台写入器：封装底层字节输出，实现 `fmt::Write` trait
struct Stdout;

impl Write for Stdout {
    /// 将格式化字符串的每个字节通过 SBI 输出
    fn write_str(&mut self, s: &str) -> fmt::Result {
        for c in s.bytes() {
            console_putchar(c as usize);
        }
        Ok(())
    }
}

/// 全局控制台锁（确保多线程/中断环境下输出不交叉）
static STDOUT: Mutex<Stdout> = Mutex::new(Stdout);

/// 内核内部格式化打印函数（被宏调用）
pub fn print(args: fmt::Arguments) {
    STDOUT.lock().write_fmt(args).unwrap();
}

/// 类似标准库的 `print!` 宏
///
/// # 示例
/// ```
/// print!("当前 pid = {}", pid);
/// ```
#[macro_export]
macro_rules! print {
    ($fmt:literal $(, $($arg:tt)+)?) => {
        $crate::console::print(format_args!($fmt $(, $($arg)+)?))
    }
}

/// 类似标准库的 `println!` 宏（自动追加换行）
///
/// # 示例
/// ```
/// println!("内核初始化完成");
/// println!("物理内存范围: {:#x} - {:#x}", start, end);
/// ```
#[macro_export]
macro_rules! println {
    () => ($crate::print!("\n"));
    ($fmt:literal $(, $($arg:tt)+)?) => {
        $crate::console::print(format_args!(concat!($fmt, "\n") $(, $($arg)+)?))
    }
}
