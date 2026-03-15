//! 内核堆分配器
//!
//! Rust 的动态内存分配（Vec、Box、Arc 等）需要一个实现了 `GlobalAlloc` trait 的全局分配器。
//! 在没有操作系统的裸机环境中，我们使用 `buddy_system_allocator` crate 提供的
//! Buddy System 算法作为内核堆。
//!
//! Buddy System 原理：
//! - 将内存划分为大小为 2^n 的块
//! - 分配时找最小满足需求的块，分裂多余的
//! - 释放时尝试合并相邻的"伙伴"块
//! - 时间复杂度 O(log n)，碎片化程度低

use crate::config::KERNEL_HEAP_SIZE;
use buddy_system_allocator::LockedHeap;

/// 全局堆分配器实例
/// `#[global_allocator]` 告诉 Rust 编译器使用此分配器处理所有堆内存请求
#[global_allocator]
static HEAP_ALLOCATOR: LockedHeap<32> = LockedHeap::<32>::empty();

/// 内核堆内存区域（静态字节数组，在 BSS 段中预留空间）
///
/// 大小由 `KERNEL_HEAP_SIZE` 决定（默认 8 MB）。
/// 这块空间在链接时就确定了，运行时将其交给 buddy allocator 管理。
static mut HEAP_SPACE: [u8; KERNEL_HEAP_SIZE] = [0; KERNEL_HEAP_SIZE];

/// 初始化内核堆分配器
///
/// 必须在任何使用 Vec/Box/Arc 的代码之前调用。
/// 如果忘记调用，使用堆内存时会触发 `alloc_error_handler`。
pub fn init_heap() {
    unsafe {
        // 将预留的静态内存区域注册到 buddy allocator
        HEAP_ALLOCATOR.lock().init(
            HEAP_SPACE.as_ptr() as usize, // 堆的起始地址
            KERNEL_HEAP_SIZE,             // 堆的大小
        );
    }
}

/// 堆内存分配失败的处理函数
///
/// 当 Vec/Box 等无法分配内存时调用此函数。
/// 通常意味着堆内存耗尽（8 MB 对于教学内核足够）。
#[alloc_error_handler]
pub fn handle_alloc_error(layout: core::alloc::Layout) -> ! {
    panic!("堆内存分配失败: {:?}", layout);
}

/// 测试堆分配器是否工作正常
#[allow(unused)]
pub fn heap_test() {
    use alloc::boxed::Box;
    use alloc::vec::Vec;
    
    // 测试 Box 分配
    let a = Box::new(5);
    assert_eq!(*a, 5);
    
    // 测试 Vec 动态分配和扩容
    let mut v: Vec<usize> = Vec::new();
    for i in 0..500 {
        v.push(i);
    }
    for i in 0..500 {
        assert_eq!(v[i], i);
    }
    
    println!("[heap_test] 堆分配器测试通过！");
}
