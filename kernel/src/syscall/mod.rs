//! 系统调用分发模块
//!
//! 系统调用是用户程序请求内核服务的唯一合法途径。
//! 用户程序通过 `ecall` 指令陷入内核，内核根据 a7 寄存器中的系统调用号分发。
//!
//! 系统调用号参考 Linux RISC-V ABI
pub mod fs;
pub mod process;

/// 系统调用号定义（与 Linux RISC-V 兼容）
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

/// 系统调用分发函数
///
/// 由 trap 处理器调用，根据 a7（syscall_id）将调用路由到具体实现函数。
///
/// 返回值会被写入用户 TrapContext 的 a0 寄存器，作为系统调用的返回值。
pub fn syscall(syscall_id: usize, args: [usize; 3]) -> isize {
    match syscall_id {
        SYSCALL_READ    => fs::sys_read(args[0], args[1] as *const u8, args[2]),
        SYSCALL_WRITE   => fs::sys_write(args[0], args[1] as *const u8, args[2]),
        SYSCALL_OPEN    => fs::sys_open(args[0] as *const u8, args[1] as u32),
        SYSCALL_CLOSE   => fs::sys_close(args[0]),
        SYSCALL_EXIT    => process::sys_exit(args[0] as i32),
        SYSCALL_YIELD   => process::sys_yield(),
        SYSCALL_GET_TIME => process::sys_get_time(),
        SYSCALL_GETPID  => process::sys_getpid(),
        SYSCALL_FORK    => process::sys_fork(),
        SYSCALL_EXEC    => process::sys_exec(args[0] as *const u8),
        SYSCALL_WAITPID => process::sys_waitpid(args[0] as isize, args[1] as *mut i32),
        _ => {
            panic!("未知系统调用 id: {}", syscall_id);
        }
    }
}
