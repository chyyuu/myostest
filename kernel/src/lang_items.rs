//! Rust 语言运行时支持项
use crate::println;
use crate::sbi::shutdown;
use core::panic::PanicInfo;

/// Rust panic 处理函数
///
/// 当内核代码执行 `panic!("...")` 或遇到不可恢复错误时，此函数被调用。
#[panic_handler]
fn panic(info: &PanicInfo) -> ! {
    if let Some(location) = info.location() {
        println!(
            "\n[KERNEL PANIC] 发生在 {}:{}\n  消息: {}",
            location.file(),
            location.line(),
            info  // PanicInfo 本身实现了 Display
        );
    } else {
        println!("\n[KERNEL PANIC] {}", info);
    }
    shutdown()
}
