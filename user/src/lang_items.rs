//! 用户态语言运行时支持
use crate::println;
use crate::syscall::sys_exit;
use core::panic::PanicInfo;

#[panic_handler]
fn panic(info: &PanicInfo) -> ! {
    if let Some(location) = info.location() {
        println!(
            "[user panic] 发生在 {}:{}: {}",
            location.file(), location.line(), info
        );
    } else {
        println!("[user panic] {}", info);
    }
    sys_exit(-1);
    unreachable!()
}
