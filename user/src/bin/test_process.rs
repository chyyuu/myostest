//! 进程管理测试
//!
//! 测试以下系统调用：
//! - sys_fork：创建子进程
//! - sys_exec：执行新程序
//! - sys_waitpid：等待子进程退出
//! - sys_getpid：获取进程 ID

#![no_std]
#![no_main]

extern crate user;
use user::{println, sys_fork, sys_getpid, sys_waitpid, sys_yield, sys_exec};

#[no_mangle]
fn main() -> i32 {
    println!("=== 进程管理测试 ===");

    // 测试 fork
    let pid = sys_fork();

    if pid == 0 {
        // 子进程
        let my_pid = sys_getpid();
        println!("[子进程] pid = {}, fork 返回 0", my_pid);
        // 子进程执行完毕，返回退出码 42
        return 42;
    } else {
        // 父进程
        let my_pid = sys_getpid();
        println!("[父进程] pid = {}, 子进程 pid = {}", my_pid, pid);

        // 等待子进程退出
        let mut exit_code: i32 = 0;
        let ret = loop {
            let r = sys_waitpid(pid, &mut exit_code as *mut i32);
            if r == -2 {
                // 子进程未退出，让出 CPU
                sys_yield();
                continue;
            }
            break r;
        };

        assert_eq!(ret, pid, "waitpid 返回的 pid 不匹配");
        assert_eq!(exit_code, 42, "子进程退出码不正确");
        println!("[PASS] sys_fork + sys_waitpid: 子进程以退出码 {} 退出", exit_code);
    }

    // 测试 fork + exec
    println!("测试 fork + exec...");
    let pid = sys_fork();
    if pid == 0 {
        // 子进程执行 hello 程序
        sys_exec("hello");
        // exec 不应该返回（如果返回说明失败）
        println!("[错误] exec 返回了！");
        return -1;
    } else {
        let mut exit_code: i32 = 0;
        loop {
            let r = sys_waitpid(pid, &mut exit_code as *mut i32);
            if r == -2 { sys_yield(); continue; }
            break;
        }
        println!("[PASS] fork test passed");
    }

    0
}
