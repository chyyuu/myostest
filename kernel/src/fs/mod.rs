//! 文件系统子系统（T08 实现）
pub mod layout;
pub mod bitmap;
pub mod inode;
pub mod vfs;
pub mod stdio;

pub use vfs::OSInode;
pub use stdio::{Stdin, Stdout};

use alloc::sync::Arc;

/// 块设备 trait：抽象块设备的读写接口
///
/// 文件系统不直接操作硬件，而是通过此 trait 与块设备交互。
/// 这样文件系统代码可以在任何实现了此 trait 的设备上工作（virtio-blk、内存设备等）。
pub trait BlockDevice: Send + Sync {
    /// 读取第 `block_id` 块的数据到 `buf`
    /// 每块 512 字节（BLOCK_SIZE），buf.len() 必须为 512
    fn read_block(&self, block_id: usize, buf: &mut [u8]);
    /// 将 `buf` 写入第 `block_id` 块
    fn write_block(&self, block_id: usize, buf: &[u8]);
}

/// 文件 trait：抽象可读写的文件对象
pub trait File: Send + Sync {
    fn readable(&self) -> bool;
    fn writable(&self) -> bool;
    fn read(&self, buf: crate::mm::UserBuffer) -> usize;
    fn write(&self, buf: crate::mm::UserBuffer) -> usize;
}

/// 初始化文件系统
pub fn init() {
    // T08 完整实现：挂载 SimpleFS
    inode::init_fs();
    println!("[fs] 文件系统初始化完成，文件列表:");
    inode::list_files();
}

/// 打开文件（返回 OSInode）
pub fn open_file(name: &str, flags: OpenFlags) -> Option<Arc<OSInode>> {
    inode::open_file(name, flags)
}

bitflags::bitflags! {
    pub struct OpenFlags: u32 {
        const RDONLY = 0;
        const WRONLY = 1 << 0;
        const RDWR   = 1 << 1;
        const CREATE = 1 << 9;
        const TRUNC  = 1 << 10;
    }
}

impl OpenFlags {
    pub fn read_write(&self) -> (bool, bool) {
        if self.is_empty() {
            (true, false)
        } else if self.contains(Self::WRONLY) {
            (false, true)
        } else {
            (true, true)
        }
    }
}
