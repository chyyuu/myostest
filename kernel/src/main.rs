//! 内核入口占位（T02 实现）
#![no_std]
#![no_main]

core::arch::global_asm!(include_str!("entry.S"));

#[no_mangle]
pub fn rust_main() -> ! {
    loop {}
}

#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    loop {}
}
