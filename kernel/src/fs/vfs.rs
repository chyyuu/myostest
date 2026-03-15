//! 虚拟文件系统层（VFS）
//!
//! OSInode 是内核中打开文件的抽象，包含：
//! - 文件的 inode 编号
//! - 当前读写偏移量
//! - 读/写权限标志

use super::inode::SimpleFS;
use super::File;
use crate::mm::UserBuffer;
use alloc::sync::Arc;
use spin::Mutex;

/// 内核中打开文件的表示
pub struct OSInode {
    readable: bool,
    writable: bool,
    inode_id: usize,
    offset: Mutex<usize>,  // 当前读写位置（需要互斥保护）
    fs: Arc<Mutex<SimpleFS>>,
}

impl OSInode {
    pub fn new(readable: bool, writable: bool, inode_id: usize, fs: Arc<Mutex<SimpleFS>>) -> Self {
        Self { readable, writable, inode_id, offset: Mutex::new(0), fs }
    }

    /// 将整个文件内容读入 Vec（用于 exec 加载 ELF）
    pub fn read_all(&self) -> alloc::vec::Vec<u8> {
        let fs = self.fs.lock();
        let inode = fs.read_inode(self.inode_id);
        let size = inode.size as usize;
        let mut data = alloc::vec![0u8; size];
        drop(inode);
        fs.read_at(self.inode_id, 0, &mut data);
        data
    }
}

impl File for OSInode {
    fn readable(&self) -> bool { self.readable }
    fn writable(&self) -> bool { self.writable }

    fn read(&self, mut buf: UserBuffer) -> usize {
        let mut offset = self.offset.lock();
        let fs = self.fs.lock();
        let mut total = 0;
        for slice in buf.buffers.iter_mut() {
            let read = fs.read_at(self.inode_id, *offset, slice);
            if read == 0 { break; }
            *offset += read;
            total += read;
        }
        total
    }

    fn write(&self, buf: UserBuffer) -> usize {
        let mut offset = self.offset.lock();
        let mut fs = self.fs.lock();
        let mut total = 0;
        for slice in buf.buffers.iter() {
            let written = fs.write_at(self.inode_id, *offset, slice);
            *offset += written;
            total += written;
        }
        total
    }
}
