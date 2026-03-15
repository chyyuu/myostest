//! 简单交互式 Shell
//!
//! 实现最基本的 Shell 功能：
//! - 显示提示符
//! - 读取用户输入的命令名称
//! - 通过 fork + exec 执行命令
//! - 等待命令完成

#![no_std]
#![no_main]

extern crate user;
#[macro_use]
extern crate alloc;

use alloc::string::String;
use alloc::vec::Vec;
use user::{print, println, sys_fork, sys_waitpid, sys_yield, sys_exec, sys_read};

const LF: u8 = b'\n';   // 换行
const CR: u8 = b'\r';   // 回车
const BS: u8 = 8;       // 退格（Backspace）
const DEL: u8 = 127;    // Delete

#[no_mangle]
fn main() -> i32 {
    println!("====================================");
    println!(" RISC-V 教学操作系统 Shell");
    println!(" 输入程序名称执行（如: hello）");
    println!(" 支持的程序: hello test_basic test_process test_fs");
    println!("====================================");

    let mut line = String::new();
    print!("$ ");

    loop {
        let mut c = [0u8; 1];
        let n = sys_read(0, &mut c);  // 从 stdin 读一个字符
        if n <= 0 { continue; }

        match c[0] {
            LF | CR => {
                println!();  // 换行
                if !line.is_empty() {
                    let cmd = String::from(line.trim());
                    line.clear();

                    // fork 子进程执行命令
                    let pid = sys_fork();
                    if pid == 0 {
                        // 子进程：执行命令（需要 null 结尾的字符串）
                        let mut cmd_null = cmd.clone();
                        cmd_null.push('\0');
                        sys_exec(cmd_null.as_str());
                        println!("命令 '{}' 未找到", cmd);
                        return -1;
                    } else {
                        // 父进程：等待子进程完成
                        let mut exit_code: i32 = 0;
                        loop {
                            let r = sys_waitpid(pid, &mut exit_code as *mut i32);
                            if r == -2 { sys_yield(); continue; }
                            break;
                        }
                        if exit_code != 0 {
                            println!("退出码: {}", exit_code);
                        }
                    }
                }
                print!("$ ");
            }
            BS | DEL => {
                // 退格处理
                if !line.is_empty() {
                    print!("\x08 \x08");  // 覆盖最后一个字符
                    line.pop();
                }
            }
            c => {
                // 普通字符：显示并追加到缓冲区
                print!("{}", c as char);
                line.push(c as char);
            }
        }
    }
}
