//! Hello World 用户程序
//!
//! 最简单的用户程序，验证：
//! 1. 用户程序可以成功加载和运行
//! 2. sys_write 系统调用可以输出字符串
//! 3. sys_exit 正常退出

#![no_std]
#![no_main]

extern crate user;
use user::println;

#[no_mangle]
fn main() -> i32 {
    println!("Hello from userspace!");
    println!("用户程序正常运行，sys_write 系统调用工作正常");
    0 // 退出码 0 表示成功
}
