//! 文件系统测试
//!
//! 测试以下系统调用：
//! - sys_open：打开文件
//! - sys_read：读取文件内容
//! - sys_close：关闭文件

#![no_std]
#![no_main]

extern crate user;
#[macro_use]
extern crate alloc;
use alloc::vec::Vec;
use user::{println, sys_open, sys_read, sys_close};

#[no_mangle]
fn main() -> i32 {
    println!("=== 文件系统测试 ===");

    // 测试打开 hello 程序（作为文件）
    let fd = sys_open("hello\0", 0); // 只读模式
    if fd < 0 {
        println!("[FAIL] 无法打开 hello 文件 (fd={})", fd);
        return -1;
    }
    println!("[PASS] sys_open('hello'): fd = {}", fd);

    // 读取前 4 字节（ELF magic: 0x7f 'E' 'L' 'F'）
    let mut buf = [0u8; 4];
    let n = sys_read(fd as usize, &mut buf);
    assert_eq!(n, 4, "读取字节数不正确");
    assert_eq!(&buf, &[0x7f, b'E', b'L', b'F'], "ELF magic 不匹配");
    println!("[PASS] sys_read: 读取 ELF magic = {:?}", &buf);

    // 关闭文件
    let ret = sys_close(fd as usize);
    assert_eq!(ret, 0, "sys_close 失败");
    println!("[PASS] sys_close 成功");

    println!("[PASS] fs test passed");
    0
}
