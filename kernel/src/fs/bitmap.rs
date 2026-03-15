//! 磁盘位图操作（T08 实现）
use super::layout::BLOCK_SIZE;
use alloc::sync::Arc;
use super::BlockDevice;

/// 位图管理器
pub struct Bitmap {
    start_block_id: usize,
    blocks: usize,
}

impl Bitmap {
    pub fn new(start_block_id: usize, blocks: usize) -> Self {
        Self { start_block_id, blocks }
    }

    /// 分配一个空闲位，返回其索引
    pub fn alloc(&self, block_device: &Arc<dyn BlockDevice>) -> Option<usize> {
        for block_id in 0..self.blocks {
            let mut buf = [0u8; BLOCK_SIZE];
            block_device.read_block(self.start_block_id + block_id, &mut buf);
            for byte_idx in 0..BLOCK_SIZE {
                if buf[byte_idx] != 0xFF {
                    for bit in 0..8 {
                        if buf[byte_idx] & (1 << bit) == 0 {
                            buf[byte_idx] |= 1 << bit;
                            block_device.write_block(self.start_block_id + block_id, &buf);
                            return Some(block_id * BLOCK_SIZE * 8 + byte_idx * 8 + bit);
                        }
                    }
                }
            }
        }
        None
    }

    /// 释放一个位
    pub fn dealloc(&self, block_device: &Arc<dyn BlockDevice>, bit: usize) {
        let (block_id, byte_idx, bit_idx) = decompose(bit);
        let mut buf = [0u8; BLOCK_SIZE];
        block_device.read_block(self.start_block_id + block_id, &mut buf);
        buf[byte_idx] &= !(1u8 << bit_idx);
        block_device.write_block(self.start_block_id + block_id, &buf);
    }
}

fn decompose(mut bit: usize) -> (usize, usize, usize) {
    let block_id = bit / (BLOCK_SIZE * 8);
    bit %= BLOCK_SIZE * 8;
    (block_id, bit / 8, bit % 8)
}
