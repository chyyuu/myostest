//! virtio-blk 块设备驱动
//!
//! virtio 是一种标准化的虚拟设备接口，QEMU 实现了它。
//! virtio-blk 通过 MMIO（内存映射 I/O）与块设备通信：
//! 内核将控制寄存器和数据通过内存映射访问，驱动通过 virtqueue（虚拟队列）传输请求。
//!
//! QEMU virt 机器 virtio-mmio 地址：0x10001000（第一个 virtio 设备槽）
//! 使用 virtio-drivers crate 0.7 实现完整的 virtio 协议栈

use crate::config::VIRTIO0;
use crate::fs::BlockDevice;
use crate::mm::address::{PhysAddr, VirtAddr};
use crate::mm::frame_allocator::{frame_alloc, FrameTracker};
use alloc::vec::Vec;
use alloc::sync::Arc;
use core::ptr::NonNull;
use spin::{Lazy, Mutex};
use virtio_drivers::{
    device::blk::VirtIOBlk,
    BufferDirection, Hal, PhysAddr as VirtioPhysAddr,
    transport::mmio::{MmioTransport, VirtIOHeader},
};

/// 全局块设备实例
pub static BLOCK_DEVICE: Lazy<Arc<dyn BlockDevice>> = Lazy::new(|| {
    Arc::new(VirtIOBlock::new())
});

/// 初始化 virtio-blk 驱动
pub fn init_virtio_blk() {
    let _ = &*BLOCK_DEVICE;
    println!("[virtio_blk] virtio-blk 驱动初始化完成");
}

/// virtio-blk 块设备包装
pub struct VirtIOBlock(Mutex<VirtIOBlk<VirtioHal, MmioTransport>>);

impl VirtIOBlock {
    pub fn new() -> Self {
        // 从 MMIO 地址创建传输层
        let header = NonNull::new(VIRTIO0 as *mut VirtIOHeader).unwrap();
        let transport = unsafe { MmioTransport::new(header) }
            .expect("无效的 virtio MMIO 头部，请检查 QEMU 启动参数");
        let blk = VirtIOBlk::<VirtioHal, MmioTransport>::new(transport)
            .expect("virtio-blk 初始化失败");
        Self(Mutex::new(blk))
    }
}

/// virtio-blk 扇区大小（固定 512 字节，virtio 规范要求）
const SECTOR_SIZE: usize = 512;

impl BlockDevice for VirtIOBlock {
    /// 读取一个文件系统逻辑块（4KB）
    ///
    /// 文件系统使用 4KB 逻辑块，而 virtio-blk 使用 512 字节扇区。
    /// 因此每次逻辑块读取 = 连续读取 4096/512 = 8 个扇区。
    fn read_block(&self, block_id: usize, buf: &mut [u8]) {
        let sectors_per_block = buf.len() / SECTOR_SIZE;
        let start_sector = block_id * sectors_per_block;
        for i in 0..sectors_per_block {
            self.0
                .lock()
                .read_blocks(start_sector + i, &mut buf[i * SECTOR_SIZE..(i + 1) * SECTOR_SIZE])
                .expect("virtio-blk 读扇区失败");
        }
    }

    /// 写入一个文件系统逻辑块（4KB）
    fn write_block(&self, block_id: usize, buf: &[u8]) {
        let sectors_per_block = buf.len() / SECTOR_SIZE;
        let start_sector = block_id * sectors_per_block;
        for i in 0..sectors_per_block {
            self.0
                .lock()
                .write_blocks(start_sector + i, &buf[i * SECTOR_SIZE..(i + 1) * SECTOR_SIZE])
                .expect("virtio-blk 写扇区失败");
        }
    }
}

/// virtio-drivers 硬件抽象层实现
///
/// virtio-drivers 需要操作系统提供 DMA 内存分配和地址转换服务。
/// 我们基于内核的物理帧分配器实现这些功能。
pub struct VirtioHal;

/// 全局 DMA 帧追踪器（防止 DMA 内存被提前释放）
static DMA_FRAMES: Mutex<Vec<FrameTracker>> = Mutex::new(Vec::new());

/// SAFETY: 我们保证实现满足 Hal trait 的安全要求
unsafe impl Hal for VirtioHal {
    /// 分配 DMA 内存：返回（物理地址，虚拟地址指针）
    fn dma_alloc(pages: usize, _direction: BufferDirection) -> (VirtioPhysAddr, NonNull<u8>) {
        // 分配连续物理页
        // 注意：简单起见我们假设连续分配的页是物理连续的
        // 在真实的 buddy allocator 中需要特殊支持连续分配
        let mut frames = DMA_FRAMES.lock();
        let mut base_ppn = None;
        for i in 0..pages {
            let frame = frame_alloc().expect("DMA 内存分配失败");
            if i == 0 {
                base_ppn = Some(frame.ppn.0);
            }
            frames.push(frame);
        }
        let ppn = base_ppn.unwrap();
        let pa = PhysAddr(ppn << 12).0;
        let va = NonNull::new(pa as *mut u8).unwrap();
        (pa, va)
    }

    /// 释放 DMA 内存
    unsafe fn dma_dealloc(paddr: VirtioPhysAddr, _vaddr: NonNull<u8>, pages: usize) -> i32 {
        let ppn_base = paddr >> 12;
        let mut frames = DMA_FRAMES.lock();
        frames.retain(|f| {
            let ppn = f.ppn.0;
            ppn < ppn_base || ppn >= ppn_base + pages
        });
        0
    }

    /// 将 MMIO 物理地址转换为可访问的虚拟地址
    ///
    /// 在内核恒等映射下，物理地址 = 虚拟地址
    unsafe fn mmio_phys_to_virt(paddr: VirtioPhysAddr, _size: usize) -> NonNull<u8> {
        NonNull::new(paddr as *mut u8).unwrap()
    }

    /// 将 DMA 缓冲区共享给设备（返回设备可访问的物理地址）
    ///
    /// 在我们的简单实现中，内核使用恒等映射，虚拟地址即物理地址
    unsafe fn share(buffer: NonNull<[u8]>, _direction: BufferDirection) -> VirtioPhysAddr {
        let vaddr = buffer.as_ptr() as *mut u8 as usize;
        // 内核恒等映射：虚拟地址 = 物理地址
        vaddr
    }

    /// 解除 DMA 缓冲区共享（如有必要，将设备写入的数据拷贝回原缓冲区）
    ///
    /// 在简单实现中（恒等映射），不需要拷贝
    unsafe fn unshare(_paddr: VirtioPhysAddr, _buffer: NonNull<[u8]>, _direction: BufferDirection) {
        // no-op: 设备和 CPU 使用相同的内存，不需要拷贝
    }
}
