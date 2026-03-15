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
use crate::mm::page_table::PageTable;
use alloc::vec::Vec;
use alloc::sync::Arc;
use core::ptr::NonNull;
use spin::{Lazy, Mutex};
use virtio_drivers::{
    device::blk::VirtIOBlk,
    BufferDirection, Hal, PhysAddr as VirtioPhysAddr,
    transport::mmio::{MmioTransport, VirtIOHeader},
};

/// virtio-blk 扇区大小（固定 512 字节，virtio 规范要求）
const SECTOR_SIZE: usize = 512;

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

impl BlockDevice for VirtIOBlock {
    /// 读取一个文件系统逻辑块（4KB）
    ///
    /// 关键：使用物理页对齐的 DMA 缓冲区，避免跨物理页边界的 DMA 问题。
    /// 内核栈使用帧映射（Framed），物理页不连续；若 DMA 缓冲区在栈上跨页，
    /// virtio 设备会向错误的物理地址写数据（DMA 按物理地址线性写）。
    /// 通过 frame_alloc() 分配的 4KB 恒等映射页面，VA=PA，保证 DMA 正确性。
    fn read_block(&self, block_id: usize, buf: &mut [u8]) {
        assert_eq!(buf.len(), crate::fs::layout::BLOCK_SIZE);
        // 分配恒等映射的物理页作为 DMA 缓冲区（VA = PA，4KB对齐）
        let dma_frame = frame_alloc().expect("DMA 帧分配失败");
        let dma_pa = dma_frame.ppn.0 << 12;
        let dma_va = dma_pa as *mut u8; // 恒等映射：VA = PA
        let sectors_per_block = buf.len() / SECTOR_SIZE;
        let start_sector = block_id * sectors_per_block;
        for i in 0..sectors_per_block {
            let sector_slice = unsafe {
                core::slice::from_raw_parts_mut(dma_va.add(i * SECTOR_SIZE), SECTOR_SIZE)
            };
            self.0
                .lock()
                .read_blocks(start_sector + i, sector_slice)
                .expect("virtio-blk 读扇区失败");
        }
        // 从 DMA 缓冲区复制到目标（此时 dma_frame drop 后物理帧归还分配器）
        unsafe {
            let dma_buf = core::slice::from_raw_parts(dma_va, buf.len());
            buf.copy_from_slice(dma_buf);
        }
    }

    /// 写入一个文件系统逻辑块（4KB）
    fn write_block(&self, block_id: usize, buf: &[u8]) {
        assert_eq!(buf.len(), crate::fs::layout::BLOCK_SIZE);
        // 同样使用恒等映射的物理页 DMA 缓冲区
        let dma_frame = frame_alloc().expect("DMA 帧分配失败");
        let dma_pa = dma_frame.ppn.0 << 12;
        let dma_va = dma_pa as *mut u8;
        // 先将数据复制到 DMA 缓冲区
        unsafe {
            let dma_buf = core::slice::from_raw_parts_mut(dma_va, buf.len());
            dma_buf.copy_from_slice(buf);
        }
        let sectors_per_block = buf.len() / SECTOR_SIZE;
        let start_sector = block_id * sectors_per_block;
        for i in 0..sectors_per_block {
            let sector_slice = unsafe {
                core::slice::from_raw_parts(dma_va.add(i * SECTOR_SIZE), SECTOR_SIZE)
            };
            self.0
                .lock()
                .write_blocks(start_sector + i, sector_slice)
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
    /// 关键：virtio 设备使用物理地址（DMA），必须将内核虚拟地址转换为物理地址。
    /// - 对于内核代码段/数据段（恒等映射）：VA = PA
    /// - 对于内核栈（帧映射，高虚拟地址）：VA ≠ PA，必须查页表翻译
    unsafe fn share(buffer: NonNull<[u8]>, _direction: BufferDirection) -> VirtioPhysAddr {
        let vaddr = buffer.as_ptr() as *mut u8 as usize;
        // 通过内核页表将虚拟地址翻译为物理地址
        // 这对内核栈（帧映射）和恒等映射区域都正确
        let page_table = PageTable::from_token(
            crate::mm::memory_set::kernel_token()
        );
        let va = VirtAddr::from(vaddr);
        page_table.translate_va(va)
            .expect("VirtioHal::share: 无效的内核虚拟地址")
            .0
    }

    /// 解除 DMA 缓冲区共享（如有必要，将设备写入的数据拷贝回原缓冲区）
    ///
    /// 在简单实现中（恒等映射），不需要拷贝
    unsafe fn unshare(_paddr: VirtioPhysAddr, _buffer: NonNull<[u8]>, _direction: BufferDirection) {
        // no-op: 设备和 CPU 使用相同的内存，不需要拷贝
    }
}
