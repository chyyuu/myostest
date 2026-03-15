//! 设备驱动子系统
pub mod virtio_blk;

pub use virtio_blk::BLOCK_DEVICE;

/// 初始化设备驱动
pub fn init() {
    virtio_blk::init_virtio_blk();
}
