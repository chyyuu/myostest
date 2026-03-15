//! 物理/虚拟地址与页号类型
//!
//! RISC-V Sv39 地址格式（T03 实现占位）
use crate::config::{PAGE_SIZE, PAGE_SIZE_BITS};

/// 物理地址（56位有效）
#[derive(Copy, Clone, Ord, PartialOrd, Eq, PartialEq, Debug)]
pub struct PhysAddr(pub usize);

/// 虚拟地址（39位有效）
#[derive(Copy, Clone, Ord, PartialOrd, Eq, PartialEq, Debug)]
pub struct VirtAddr(pub usize);

/// 物理页号
#[derive(Copy, Clone, Ord, PartialOrd, Eq, PartialEq, Debug)]
pub struct PhysPageNum(pub usize);

/// 虚拟页号
#[derive(Copy, Clone, Ord, PartialOrd, Eq, PartialEq, Debug)]
pub struct VirtPageNum(pub usize);

impl PhysAddr {
    pub fn page_offset(&self) -> usize { self.0 & (PAGE_SIZE - 1) }
    pub fn floor(&self) -> PhysPageNum { PhysPageNum(self.0 / PAGE_SIZE) }
    pub fn ceil(&self) -> PhysPageNum { PhysPageNum((self.0 + PAGE_SIZE - 1) / PAGE_SIZE) }
    pub fn aligned(&self) -> bool { self.page_offset() == 0 }
}
impl From<usize> for PhysAddr { fn from(v: usize) -> Self { Self(v) } }
impl From<PhysAddr> for usize { fn from(v: PhysAddr) -> Self { v.0 } }
impl From<PhysPageNum> for PhysAddr { fn from(v: PhysPageNum) -> Self { Self(v.0 << PAGE_SIZE_BITS) } }

impl PhysPageNum {
    /// 获取此物理页的字节数组（可变引用）
    pub fn get_bytes_array(&self) -> &'static mut [u8] {
        let pa: PhysAddr = (*self).into();
        unsafe { core::slice::from_raw_parts_mut(pa.0 as *mut u8, PAGE_SIZE) }
    }
    /// 获取此物理页的 PTE 数组（Sv39 每页512个PTE）
    pub fn get_pte_array(&self) -> &'static mut [crate::mm::page_table::PageTableEntry] {
        let pa: PhysAddr = (*self).into();
        unsafe { core::slice::from_raw_parts_mut(pa.0 as *mut _, 512) }
    }
    /// 将此物理页解释为某类型的可变引用
    pub fn get_mut<T>(&self) -> &'static mut T {
        let pa: PhysAddr = (*self).into();
        unsafe { (pa.0 as *mut T).as_mut().unwrap() }
    }
}
impl From<usize> for PhysPageNum { fn from(v: usize) -> Self { Self(v) } }
impl From<PhysPageNum> for usize { fn from(v: PhysPageNum) -> Self { v.0 } }

impl VirtAddr {
    pub fn page_offset(&self) -> usize { self.0 & (PAGE_SIZE - 1) }
    pub fn floor(&self) -> VirtPageNum { VirtPageNum(self.0 / PAGE_SIZE) }
    pub fn ceil(&self) -> VirtPageNum { VirtPageNum((self.0 + PAGE_SIZE - 1) / PAGE_SIZE) }
    pub fn aligned(&self) -> bool { self.page_offset() == 0 }
}
impl From<usize> for VirtAddr { fn from(v: usize) -> Self { Self(v & ((1 << 39) - 1)) } }
impl From<VirtAddr> for usize { fn from(v: VirtAddr) -> Self { v.0 } }
impl From<VirtPageNum> for VirtAddr { fn from(v: VirtPageNum) -> Self { Self(v.0 << PAGE_SIZE_BITS) } }

impl VirtPageNum {
    /// 提取 Sv39 三级页号（VPN[2], VPN[1], VPN[0]）
    pub fn indexes(&self) -> [usize; 3] {
        let mut vpn = self.0;
        let mut idx = [0usize; 3];
        for i in (0..3).rev() {
            idx[i] = vpn & 511; // 每级9位
            vpn >>= 9;
        }
        idx
    }
}
impl From<usize> for VirtPageNum { fn from(v: usize) -> Self { Self(v) } }
impl From<VirtPageNum> for usize { fn from(v: VirtPageNum) -> Self { v.0 } }

/// 实现 StepByOne trait 以支持页号范围迭代
pub trait StepByOne { fn step(&mut self); }
impl StepByOne for VirtPageNum { fn step(&mut self) { self.0 += 1; } }
impl StepByOne for PhysPageNum { fn step(&mut self) { self.0 += 1; } }

/// 简单范围类型，支持步进迭代
#[derive(Copy, Clone)]
pub struct SimpleRange<T> where T: StepByOne + Copy + PartialEq + PartialOrd {
    l: T,
    r: T,
}
impl<T> SimpleRange<T> where T: StepByOne + Copy + PartialEq + PartialOrd {
    pub fn new(l: T, r: T) -> Self { Self { l, r } }
    pub fn get_start(&self) -> T { self.l }
    pub fn get_end(&self) -> T { self.r }
}
impl<T> IntoIterator for SimpleRange<T> where T: StepByOne + Copy + PartialEq + PartialOrd {
    type Item = T;
    type IntoIter = SimpleRangeIterator<T>;
    fn into_iter(self) -> Self::IntoIter { SimpleRangeIterator::new(self.l, self.r) }
}
pub struct SimpleRangeIterator<T> where T: StepByOne { current: T, end: T }
impl<T> SimpleRangeIterator<T> where T: StepByOne {
    pub fn new(l: T, r: T) -> Self { Self { current: l, end: r } }
}
impl<T> Iterator for SimpleRangeIterator<T> where T: StepByOne + Copy + PartialEq {
    type Item = T;
    fn next(&mut self) -> Option<Self::Item> {
        if self.current == self.end { None } else {
            let t = self.current;
            self.current.step();
            Some(t)
        }
    }
}

/// 虚拟页号范围类型别名
pub type VPNRange = SimpleRange<VirtPageNum>;
