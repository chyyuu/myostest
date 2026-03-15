//! 用户态公共库
//!
//! 所有用户程序都链接此库。提供：
//! - `_start`：程序入口（清零 BSS，调用 main，退出）
//! - 系统调用封装
//! - println! 宏
//! - panic handler

#![no_std]
#![feature(linkage)]

// 引入堆内存支持（用于 Vec、String 等）
extern crate alloc;

// 导出子模块
#[macro_use]
pub mod console;
pub mod lang_items;
pub mod syscall;

// 重导出常用系统调用，方便用户程序直接使用
pub use syscall::*;

use buddy_system_allocator::LockedHeap;

/// 用户态堆分配器（16 KB 用户堆）
#[global_allocator]
static HEAP: LockedHeap<32> = LockedHeap::empty();

static mut HEAP_SPACE: [u8; 16 * 1024] = [0; 16 * 1024];

fn init_heap() {
    unsafe {
        HEAP.lock().init(HEAP_SPACE.as_ptr() as usize, 16 * 1024);
    }
}

/// 用户程序入口点
///
/// 链接器将此函数放置在 `.text.entry` 段的最前面，作为 ELF 的入口点。
/// 功能：
/// 1. 清零 BSS 段（未初始化全局变量）
/// 2. 初始化用户堆
/// 3. 调用用户的 main 函数
/// 4. 用 main 的返回值调用 sys_exit
///
/// `weak` 链接：允许具体的 bin 程序覆盖此 _start（如果需要的话）
#[no_mangle]
#[link_section = ".text.entry"]
pub extern "C" fn _start() -> ! {
    // 清零 BSS 段
    clear_bss();
    // 初始化用户堆
    init_heap();
    // 调用用户 main 函数，传入退出码
    let exit_code = main();
    sys_exit(exit_code);
    unreachable!("sys_exit 不应返回")
}

/// 弱链接的 main 函数（会被用户程序的 main 覆盖）
#[linkage = "weak"]
#[no_mangle]
fn main() -> i32 {
    panic!("用户程序没有提供 main 函数！")
}

/// 清零 BSS 段（未初始化全局变量区域）
fn clear_bss() {
    extern "C" {
        fn sbss();
        fn ebss();
    }
    (sbss as usize..ebss as usize).for_each(|a| unsafe { (a as *mut u8).write_volatile(0) });
}
