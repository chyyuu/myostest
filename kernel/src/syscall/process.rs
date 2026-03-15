//! 进程管理相关系统调用
use crate::fs::{open_file, OpenFlags};
use crate::mm::translated_str;
use crate::task::{
    add_task, current_task, current_user_token,
    exit_current_and_run_next, suspend_current_and_run_next,
};
use crate::timer::get_time_ms;
use alloc::sync::Arc;

/// sys_exit(exit_code) -> !
pub fn sys_exit(exit_code: i32) -> isize {
    println!("[kernel] 进程 {} 以退出码 {} 退出", current_task().unwrap().getpid(), exit_code);
    exit_current_and_run_next(exit_code);
    unreachable!()
}

/// sys_yield() -> 0
pub fn sys_yield() -> isize {
    suspend_current_and_run_next();
    0
}

/// sys_get_time() -> ms
pub fn sys_get_time() -> isize {
    get_time_ms() as isize
}

/// sys_getpid() -> pid
pub fn sys_getpid() -> isize {
    current_task().unwrap().getpid() as isize
}

/// sys_fork() -> pid（父进程返回子 pid，子进程返回 0）
pub fn sys_fork() -> isize {
    let current_task = current_task().unwrap();
    let new_task = current_task.fork();
    let new_pid = new_task.pid.0;
    // 子进程 fork 返回值为 0（写入子进程的 a0 寄存器）
    let trap_cx = new_task.inner_exclusive_access().get_trap_cx();
    trap_cx.x[10] = 0; // a0 = 0
    add_task(new_task);
    new_pid as isize // 父进程返回子进程 pid
}

/// sys_exec(path) -> 0 或 -1
pub fn sys_exec(path: *const u8) -> isize {
    let token = current_user_token();
    let path = translated_str(token, path);
    if let Some(app_inode) = open_file(path.as_str(), OpenFlags::RDONLY) {
        let all_data = app_inode.read_all();
        let task = current_task().unwrap();
        task.exec(all_data.as_slice());
        0
    } else {
        -1
    }
}

/// sys_waitpid(pid, exit_code_ptr) -> pid 或 -1 或 -2
///
/// pid = -1: 等待任意子进程
/// 返回 -1: 没有指定的子进程
/// 返回 -2: 子进程还未退出（非阻塞）
pub fn sys_waitpid(pid: isize, exit_code_ptr: *mut i32) -> isize {
    let task = current_task().unwrap();
    let mut inner = task.inner_exclusive_access();

    // 查找目标子进程
    if !inner.children.iter().any(|p| pid == -1 || pid as usize == p.getpid()) {
        return -1; // 没有这个子进程
    }

    // 找已退出（Zombie）的子进程
    let pair = inner.children.iter().enumerate().find(|(_, p)| {
        p.inner_exclusive_access().is_zombie() && (pid == -1 || pid as usize == p.getpid())
    });

    if let Some((idx, _)) = pair {
        let child = inner.children.remove(idx);
        assert_eq!(Arc::strong_count(&child), 1); // 确保只剩内核持有引用
        let found_pid = child.getpid();
        let exit_code = child.inner_exclusive_access().exit_code;
        // 将退出码写入用户空间
        if !exit_code_ptr.is_null() {
            *crate::mm::translated_refmut(inner.memory_set.token(), exit_code_ptr) = exit_code;
        }
        found_pid as isize
    } else {
        -2 // 子进程还未退出
    }
}
