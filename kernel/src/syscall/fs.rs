//! 文件系统相关系统调用
use crate::fs::{open_file, OpenFlags, Stdin, Stdout};
use crate::mm::{translated_byte_buffer, translated_str, UserBuffer};
use crate::task::{current_task, current_user_token};
use alloc::sync::Arc;

/// sys_write(fd, buf, len) -> isize
///
/// 向文件描述符写入数据
pub fn sys_write(fd: usize, buf: *const u8, len: usize) -> isize {
    let token = current_user_token();
    let task = current_task().unwrap();
    let inner = task.inner_exclusive_access();
    if fd >= inner.fd_table.len() { return -1; }
    if let Some(file) = &inner.fd_table[fd] {
        let file = file.clone();
        drop(inner);
        let user_buf = UserBuffer::new(translated_byte_buffer(token, buf, len));
        file.write(user_buf) as isize
    } else { -1 }
}

/// sys_read(fd, buf, len) -> isize
///
/// 从文件描述符读取数据
pub fn sys_read(fd: usize, buf: *const u8, len: usize) -> isize {
    let token = current_user_token();
    let task = current_task().unwrap();
    let inner = task.inner_exclusive_access();
    if fd >= inner.fd_table.len() { return -1; }
    if let Some(file) = &inner.fd_table[fd] {
        let file = file.clone();
        drop(inner);
        let user_buf = UserBuffer::new(translated_byte_buffer(token, buf, len));
        file.read(user_buf) as isize
    } else { -1 }
}

/// sys_open(path, flags) -> isize (fd 或 -1)
///
/// 打开文件，返回文件描述符
pub fn sys_open(path: *const u8, flags: u32) -> isize {
    let task = current_task().unwrap();
    let token = current_user_token();
    let path = translated_str(token, path);
    let flags = OpenFlags::from_bits(flags).unwrap();
    if let Some(inode) = open_file(path.as_str(), flags) {
        let mut inner = task.inner_exclusive_access();
        let fd = inner.alloc_fd();
        inner.fd_table[fd] = Some(inode);
        fd as isize
    } else { -1 }
}

/// sys_close(fd) -> isize
///
/// 关闭文件描述符
pub fn sys_close(fd: usize) -> isize {
    let task = current_task().unwrap();
    let mut inner = task.inner_exclusive_access();
    if fd >= inner.fd_table.len() { return -1; }
    if inner.fd_table[fd].is_none() { return -1; }
    inner.fd_table[fd].take(); // Drop 文件对象，关闭文件
    0
}
