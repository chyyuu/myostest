//! 基础系统调用测试
//!
//! 测试以下系统调用：
//! - sys_write：字符输出
//! - sys_getpid：获取进程 ID
//! - sys_get_time：获取系统时间
//! - sys_yield：让出 CPU

#![no_std]
#![no_main]

extern crate user;
use user::{println, sys_get_time, sys_getpid, sys_yield};

#[no_mangle]
fn main() -> i32 {
    println!("=== 基础系统调用测试 ===");

    // 测试 getpid
    let pid = sys_getpid();
    assert!(pid >= 0, "getpid 返回负值");
    println!("[PASS] sys_getpid: pid = {}", pid);

    // 测试 get_time
    let t1 = sys_get_time();
    assert!(t1 >= 0, "get_time 返回负值");
    println!("[PASS] sys_get_time: time = {} ms", t1);

    // 测试 yield（让出 CPU 几次）
    for _ in 0..3 {
        sys_yield();
    }
    let t2 = sys_get_time();
    println!("[PASS] sys_yield: {} 次 yield 后时间 = {} ms", 3, t2);

    println!("[PASS] 基础系统调用测试全部通过!");
    0
}
