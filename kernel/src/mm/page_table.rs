//! Sv39 三级页表实现
//!
//! RISC-V Sv39 分页方案：
//! - 虚拟地址 39 位，分为三个 9 位的页号（VPN[2], VPN[1], VPN[0]）和 12 位页内偏移
//! - 物理地址 56 位，高 44 位为物理页号（PPN），低 12 位为偏移
//! - 三级页表：每级有 512 个页表项（PTE），占一个 4KB 页
//! - satp 寄存器：[63:60]=MODE(8=Sv39), [59:44]=ASID, [43:0]=根页表物理页号
//!
//! 地址翻译过程：
//! VA[38:30] → 查根页表（PPN[2]） → PA of Level-1 Table
//! VA[29:21] → 查一级页表（PPN[1]） → PA of Level-0 Table
//! VA[20:12] → 查零级页表（PPN[0]） → PA of Physical Page
//! PA = PPN * 4096 + VA[11:0]

use crate::mm::address::{PhysAddr, PhysPageNum, VirtAddr, VirtPageNum};
use crate::mm::frame_allocator::{frame_alloc, FrameTracker};
use alloc::vec;
use alloc::vec::Vec;
use bitflags::bitflags;

// 页表项标志位定义
bitflags! {
    /// 页表项（PTE）的标志位
    ///
    /// RISC-V Sv39 PTE 格式（64位）：
    /// [63:54] 保留
    /// [53:10] PPN（物理页号，44位）
    /// [9:8]   RSW（软件保留）
    /// [7]     D（Dirty：页面是否被写过）
    /// [6]     A（Accessed：页面是否被访问过）
    /// [5]     G（Global：全局映射，对所有地址空间可见）
    /// [4]     U（User：用户模式可访问）
    /// [3]     X（eXecutable：可执行）
    /// [2]     W（Writable：可写）
    /// [1]     R（Readable：可读）
    /// [0]     V（Valid：此 PTE 有效）
    pub struct PTEFlags: u8 {
        const V = 1 << 0; // Valid
        const R = 1 << 1; // Read
        const W = 1 << 2; // Write
        const X = 1 << 3; // Execute
        const U = 1 << 4; // User
        const G = 1 << 5; // Global
        const A = 1 << 6; // Accessed
        const D = 1 << 7; // Dirty
    }
}

/// 页表项（Page Table Entry）
#[derive(Copy, Clone)]
#[repr(C)]
pub struct PageTableEntry {
    pub bits: usize,
}

impl PageTableEntry {
    /// 创建一个新的 PTE（指定物理页号和标志位）
    pub fn new(ppn: PhysPageNum, flags: PTEFlags) -> Self {
        // PTE 格式：PPN 存在 bits[53:10]，flags 存在 bits[7:0]
        Self { bits: ppn.0 << 10 | flags.bits() as usize }
    }

    /// 创建无效的 PTE（清零）
    pub fn empty() -> Self {
        Self { bits: 0 }
    }

    /// 提取 PTE 中的物理页号
    pub fn ppn(&self) -> PhysPageNum {
        // PPN 在 bits[53:10]，共 44 位
        (self.bits >> 10 & ((1usize << 44) - 1)).into()
    }

    /// 提取 PTE 标志位
    pub fn flags(&self) -> PTEFlags {
        PTEFlags::from_bits(self.bits as u8).unwrap()
    }

    /// 判断此 PTE 是否有效（V 位是否置位）
    pub fn is_valid(&self) -> bool {
        self.flags().contains(PTEFlags::V)
    }

    /// 判断是否为叶子节点（RWX 任意一位为 1 则为叶子，否则为中间节点）
    pub fn readable(&self) -> bool { self.flags().contains(PTEFlags::R) }
    pub fn writable(&self) -> bool { self.flags().contains(PTEFlags::W) }
    pub fn executable(&self) -> bool { self.flags().contains(PTEFlags::X) }
}

/// 页表
///
/// 包含根页表的物理帧，以及所有中间页表节点的帧（通过 Vec 保持所有权）。
/// 当 PageTable 被 Drop 时，Vec 中的所有 FrameTracker 自动归还物理帧。
pub struct PageTable {
    /// 根页表所在的物理页号（写入 satp 寄存器）
    root_ppn: PhysPageNum,
    /// 所有页表帧的 RAII 包装（保持所有权，确保 Drop 时释放）
    frames: Vec<FrameTracker>,
}

impl PageTable {
    /// 创建一个新的空页表（分配根页表帧）
    pub fn new() -> Self {
        let frame = frame_alloc().unwrap();
        let root_ppn = frame.ppn;
        Self {
            root_ppn,
            frames: vec![frame],
        }
    }

    /// 从 satp 值还原页表（只读访问，不持有帧所有权）
    pub fn from_token(satp: usize) -> Self {
        Self {
            root_ppn: PhysPageNum::from(satp & ((1usize << 44) - 1)),
            frames: Vec::new(),
        }
    }

    /// 返回此页表的 satp 寄存器值
    /// MODE=8（Sv39），ASID=0，PPN=根页表物理页号
    pub fn token(&self) -> usize {
        8usize << 60 | self.root_ppn.0
    }

    /// 查找或创建虚拟页号对应的 PTE（用于建立映射）
    ///
    /// 如果中间页表不存在，自动分配新帧创建。
    fn find_pte_create(&mut self, vpn: VirtPageNum) -> Option<&mut PageTableEntry> {
        let idxs = vpn.indexes();
        let mut ppn = self.root_ppn;
        let mut result: Option<&mut PageTableEntry> = None;
        for (i, idx) in idxs.iter().enumerate() {
            let pte = &mut ppn.get_pte_array()[*idx];
            if i == 2 {
                // 最后一级：这就是目标 PTE
                result = Some(pte);
                break;
            }
            if !pte.is_valid() {
                // 中间节点不存在，分配新帧并创建中间 PTE
                let frame = frame_alloc().unwrap();
                *pte = PageTableEntry::new(frame.ppn, PTEFlags::V);
                self.frames.push(frame);
            }
            ppn = pte.ppn();
        }
        result
    }

    /// 查找虚拟页号对应的 PTE（只读，不创建）
    fn find_pte(&self, vpn: VirtPageNum) -> Option<&PageTableEntry> {
        let idxs = vpn.indexes();
        let mut ppn = self.root_ppn;
        for (i, idx) in idxs.iter().enumerate() {
            let pte = &ppn.get_pte_array()[*idx];
            if !pte.is_valid() { return None; }
            if i == 2 { return Some(pte); }
            ppn = pte.ppn();
        }
        None
    }

    /// 建立虚拟页号 → 物理页号的映射
    pub fn map(&mut self, vpn: VirtPageNum, ppn: PhysPageNum, flags: PTEFlags) {
        let pte = self.find_pte_create(vpn).unwrap();
        assert!(!pte.is_valid(), "vpn {:?} 已映射！", vpn);
        *pte = PageTableEntry::new(ppn, flags | PTEFlags::V);
    }

    /// 解除虚拟页号的映射
    pub fn unmap(&mut self, vpn: VirtPageNum) {
        let pte = self.find_pte_create(vpn).unwrap();
        assert!(pte.is_valid(), "vpn {:?} 未映射！", vpn);
        *pte = PageTableEntry::empty();
    }

    /// 将虚拟地址翻译为物理地址（软件模拟 MMU 的地址翻译）
    pub fn translate(&self, vpn: VirtPageNum) -> Option<PageTableEntry> {
        self.find_pte(vpn).copied()
    }

    pub fn translate_va(&self, va: VirtAddr) -> Option<PhysAddr> {
        self.find_pte(va.floor()).map(|pte| {
            let aligned_pa: PhysAddr = pte.ppn().into();
            let offset = va.page_offset();
            PhysAddr(aligned_pa.0 + offset)
        })
    }
}

/// 将用户空间的 buf（可能跨多个页）复制为内核可访问的字节向量
pub fn translated_byte_buffer(token: usize, ptr: *const u8, len: usize) -> Vec<&'static mut [u8]> {
    let page_table = PageTable::from_token(token);
    let mut start = ptr as usize;
    let end = start + len;
    let mut v = Vec::new();
    while start < end {
        let start_va = VirtAddr::from(start);
        let mut vpn = start_va.floor();
        let ppn = page_table.translate(vpn).unwrap().ppn();
        vpn.0 += 1;
        let mut end_va: VirtAddr = vpn.into();
        end_va = end_va.min(VirtAddr::from(end));
        if end_va.page_offset() == 0 {
            v.push(&mut ppn.get_bytes_array()[start_va.page_offset()..]);
        } else {
            v.push(&mut ppn.get_bytes_array()[start_va.page_offset()..end_va.page_offset()]);
        }
        start = end_va.into();
    }
    v
}

/// 从用户地址空间读取一个以 null 结尾的字符串
pub fn translated_str(token: usize, ptr: *const u8) -> alloc::string::String {
    let page_table = PageTable::from_token(token);
    let mut string = alloc::string::String::new();
    let mut va = ptr as usize;
    loop {
        let ch: u8 = unsafe { *(page_table.translate_va(VirtAddr::from(va)).unwrap().0 as *const u8) };
        if ch == 0 { break; }
        string.push(ch as char);
        va += 1;
    }
    string
}

/// 从用户地址空间读取一个可变引用
pub fn translated_refmut<T>(token: usize, ptr: *mut T) -> &'static mut T {
    let page_table = PageTable::from_token(token);
    let va = ptr as usize;
    let pa = page_table.translate_va(VirtAddr::from(va)).unwrap().0;
    unsafe { (pa as *mut T).as_mut().unwrap() }
}

impl VirtAddr {
    pub fn min(self, other: VirtAddr) -> VirtAddr {
        VirtAddr(self.0.min(other.0))
    }
}
