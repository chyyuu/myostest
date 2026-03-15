//! 物理页帧分配器
//!
//! 操作系统需要管理所有的物理内存页（帧），决定哪些页空闲、哪些正在使用。
//! 我们实现一个简单的栈式分配器：
//! - 用一个 Vec 存储所有空闲页号
//! - 分配：pop 一个页号
//! - 释放：push 回去
//!
//! 这种方式的优缺点：
//! - 优点：实现简单，O(1) 分配/释放
//! - 缺点：无法知道哪些连续页是空闲的（对需要连续物理内存的设备不友好）

use crate::config::{MEMORY_END, PAGE_SIZE};
use crate::mm::address::{PhysAddr, PhysPageNum};
use alloc::vec::Vec;
use spin::Mutex;

/// 物理页帧的 RAII 包装
///
/// 当 `FrameTracker` 被 Drop 时，自动将物理页帧归还给分配器。
/// 这避免了手动释放导致的内存泄漏和重复释放。
pub struct FrameTracker {
    /// 此帧的物理页号
    pub ppn: PhysPageNum,
}

impl FrameTracker {
    pub fn new(ppn: PhysPageNum) -> Self {
        // 分配新帧时，将其内容清零（防止信息泄漏给用户进程）
        let bytes_array = ppn.get_bytes_array();
        for i in bytes_array.iter_mut() {
            *i = 0;
        }
        Self { ppn }
    }
}

impl Drop for FrameTracker {
    fn drop(&mut self) {
        // RAII：离开作用域时自动归还物理帧
        frame_dealloc(self.ppn);
    }
}

/// 栈式物理页帧分配器
///
/// 管理内核代码结束地址到物理内存末尾之间的所有空闲物理页。
struct StackFrameAllocator {
    /// 当前连续空闲区的起始页号
    current: usize,
    /// 物理内存末尾页号（不含）
    end: usize,
    /// 已回收的空闲页号列表（优先复用）
    recycled: Vec<usize>,
}

impl StackFrameAllocator {
    pub fn new() -> Self {
        Self { current: 0, end: 0, recycled: Vec::new() }
    }

    /// 初始化分配器，设置可管理的物理页号范围
    pub fn init(&mut self, l: PhysPageNum, r: PhysPageNum) {
        self.current = l.0;
        self.end = r.0;
    }

    /// 分配一个物理页帧
    pub fn alloc(&mut self) -> Option<PhysPageNum> {
        if let Some(ppn) = self.recycled.pop() {
            // 优先使用回收的页帧
            Some(ppn.into())
        } else if self.current == self.end {
            // 物理内存已耗尽
            None
        } else {
            // 从连续空闲区分配
            self.current += 1;
            Some((self.current - 1).into())
        }
    }

    /// 归还一个物理页帧
    pub fn dealloc(&mut self, ppn: PhysPageNum) {
        let ppn = ppn.0;
        // 检查：归还的页必须是已分配过的（防止 double free）
        if ppn >= self.current || self.recycled.iter().any(|&v| v == ppn) {
            panic!("Frame ppn={:#x} 未被分配，不能释放！", ppn);
        }
        self.recycled.push(ppn);
    }
}

/// 全局物理页帧分配器（用 Mutex 保护）
static FRAME_ALLOCATOR: Mutex<StackFrameAllocator> = Mutex::new(StackFrameAllocator {
    current: 0,
    end: 0,
    recycled: Vec::new(),
});

/// 初始化物理页帧分配器
///
/// 将内核结束地址到物理内存末尾的所有物理页交给分配器管理。
/// 内核代码/数据/BSS 段占用的页不在分配范围内（通过链接脚本中的 ekernel 符号获取）。
pub fn init_frame_allocator() {
    extern "C" {
        /// 链接脚本中定义的内核结束地址（ekernel）
        fn ekernel();
    }
    // 内核占用了从 KERNEL_BASE 到 ekernel 的物理页
    // 从 ekernel 的下一个对齐页开始，到物理内存末尾，都是空闲的
    let kernel_end = ekernel as usize;
    let kernel_end_ppn = PhysAddr::from(kernel_end).ceil();
    let memory_end_ppn = PhysAddr::from(MEMORY_END).floor();
    
    FRAME_ALLOCATOR.lock().init(kernel_end_ppn, memory_end_ppn);
    
    println!(
        "[frame_allocator] 物理帧范围: [{:#x}, {:#x}), 共 {} 帧 ({} MB)",
        kernel_end_ppn.0,
        memory_end_ppn.0,
        memory_end_ppn.0 - kernel_end_ppn.0,
        (memory_end_ppn.0 - kernel_end_ppn.0) * PAGE_SIZE / 1024 / 1024
    );
}

/// 分配一个物理页帧（返回带所有权的 FrameTracker）
pub fn frame_alloc() -> Option<FrameTracker> {
    FRAME_ALLOCATOR.lock().alloc().map(FrameTracker::new)
}

/// 归还一个物理页帧（通常通过 FrameTracker 的 Drop 自动触发）
pub fn frame_dealloc(ppn: PhysPageNum) {
    FRAME_ALLOCATOR.lock().dealloc(ppn);
}

/// 测试物理帧分配器
#[allow(unused)]
pub fn frame_allocator_test() {
    let mut v: Vec<FrameTracker> = Vec::new();
    for i in 0..5 {
        let frame = frame_alloc().unwrap();
        println!("[frame_test] 分配第 {} 帧: ppn={:#x}", i, frame.ppn.0);
        v.push(frame);
    }
    v.clear(); // 触发所有 FrameTracker 的 Drop，自动回收
    for i in 0..5 {
        let frame = frame_alloc().unwrap();
        println!("[frame_test] 再次分配第 {} 帧: ppn={:#x}（应与上面相同）", i, frame.ppn.0);
        v.push(frame);
    }
    println!("[frame_test] 物理帧分配器测试通过！");
}
