//! 系统调用原始封装
//!
//! 用户程序通过 `ecall` 指令请求内核服务（系统调用）。
//! RISC-V 系统调用约定：
//! - a7 寄存器：系统调用号
//! - a0~a5 寄存器：最多 6 个参数
//! - 返回值在 a0 寄存器中（isize，负数表示错误）

/// 系统调用号（与内核 syscall/mod.rs 保持一致）
pub const SYSCALL_READ: usize = 63;
pub const SYSCALL_WRITE: usize = 64;
pub const SYSCALL_OPEN: usize = 56;
pub const SYSCALL_CLOSE: usize = 57;
pub const SYSCALL_EXIT: usize = 93;
pub const SYSCALL_YIELD: usize = 124;
pub const SYSCALL_GET_TIME: usize = 169;
pub const SYSCALL_GETPID: usize = 172;
pub const SYSCALL_FORK: usize = 220;
pub const SYSCALL_EXEC: usize = 221;
pub const SYSCALL_WAITPID: usize = 260;

/// 执行系统调用的底层函数
///
/// 将参数放入 a0~a2，系统调用号放入 a7，然后执行 ecall。
/// 内核处理完毕后，返回值在 a0 中。
fn syscall(id: usize, args: [usize; 3]) -> isize {
    let mut ret: isize;
    unsafe {
        core::arch::asm!(
            "ecall",
            inlateout("a0") args[0] => ret,
            in("a1") args[1],
            in("a2") args[2],
            in("a7") id,
        );
    }
    ret
}

/// 向文件描述符写入数据
pub fn sys_write(fd: usize, buffer: &[u8]) -> isize {
    syscall(SYSCALL_WRITE, [fd, buffer.as_ptr() as usize, buffer.len()])
}

/// 从文件描述符读取数据
pub fn sys_read(fd: usize, buffer: &mut [u8]) -> isize {
    syscall(SYSCALL_READ, [fd, buffer.as_mut_ptr() as usize, buffer.len()])
}

/// 打开文件（返回文件描述符）
pub fn sys_open(path: &str, flags: u32) -> isize {
    // 路径字符串需要以 null 结尾（在栈上创建）
    // 简化处理：直接传指针（假设字符串以 null 结尾）
    syscall(SYSCALL_OPEN, [path.as_ptr() as usize, flags as usize, 0])
}

/// 关闭文件描述符
pub fn sys_close(fd: usize) -> isize {
    syscall(SYSCALL_CLOSE, [fd, 0, 0])
}

/// 退出当前进程
pub fn sys_exit(exit_code: i32) -> isize {
    syscall(SYSCALL_EXIT, [exit_code as usize, 0, 0])
}

/// 让出 CPU（主动放弃时间片）
pub fn sys_yield() -> isize {
    syscall(SYSCALL_YIELD, [0, 0, 0])
}

/// 获取当前时间（毫秒）
pub fn sys_get_time() -> isize {
    syscall(SYSCALL_GET_TIME, [0, 0, 0])
}

/// 获取当前进程 ID
pub fn sys_getpid() -> isize {
    syscall(SYSCALL_GETPID, [0, 0, 0])
}

/// 创建子进程（fork）
///
/// 父进程返回子进程 PID，子进程返回 0
pub fn sys_fork() -> isize {
    syscall(SYSCALL_FORK, [0, 0, 0])
}

/// 执行新程序（exec）
///
/// 用指定路径的程序替换当前进程的地址空间
pub fn sys_exec(path: &str) -> isize {
    // 需要 null 结尾的字符串
    let mut path_with_null = alloc::vec![0u8; path.len() + 1];
    path_with_null[..path.len()].copy_from_slice(path.as_bytes());
    syscall(SYSCALL_EXEC, [path_with_null.as_ptr() as usize, 0, 0])
}

/// 等待子进程退出
///
/// pid = -1: 等待任意子进程
/// exit_code: 存放退出码的指针（可为 null）
/// 返回退出的子进程 PID，-1 无子进程，-2 子进程未退出
pub fn sys_waitpid(pid: isize, exit_code: *mut i32) -> isize {
    syscall(SYSCALL_WAITPID, [pid as usize, exit_code as usize, 0])
}
