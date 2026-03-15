//! 用户空间缓冲区封装
//!
//! 用户传给内核的缓冲区指针可能跨越多个物理页（因为虚拟地址连续但物理不连续）。
//! UserBuffer 将这种分散的物理内存统一抽象为连续的逻辑缓冲区。
use super::translated_byte_buffer;
use alloc::vec::Vec;

/// 用户空间缓冲区（由多个物理页切片组成）
pub struct UserBuffer {
    /// 各个物理页中连续的字节切片
    pub buffers: Vec<&'static mut [u8]>,
}

impl UserBuffer {
    /// 从用户空间指针和长度创建 UserBuffer
    pub fn new(buffers: Vec<&'static mut [u8]>) -> Self {
        Self { buffers }
    }

    /// 总字节数
    pub fn len(&self) -> usize {
        self.buffers.iter().map(|b| b.len()).sum()
    }
}

impl IntoIterator for UserBuffer {
    type Item = *mut u8;
    type IntoIter = UserBufferIterator;

    fn into_iter(self) -> Self::IntoIter {
        UserBufferIterator { buffers: self.buffers, current_buffer: 0, current_idx: 0 }
    }
}

pub struct UserBufferIterator {
    buffers: Vec<&'static mut [u8]>,
    current_buffer: usize,
    current_idx: usize,
}

impl Iterator for UserBufferIterator {
    type Item = *mut u8;
    fn next(&mut self) -> Option<Self::Item> {
        if self.current_buffer >= self.buffers.len() { return None; }
        let r = &mut self.buffers[self.current_buffer][self.current_idx] as *mut _;
        if self.current_idx + 1 == self.buffers[self.current_buffer].len() {
            self.current_buffer += 1;
            self.current_idx = 0;
        } else {
            self.current_idx += 1;
        }
        Some(r)
    }
}
