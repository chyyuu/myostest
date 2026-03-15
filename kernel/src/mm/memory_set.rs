//! 地址空间管理（MemorySet）
//!
//! 每个进程（包括内核）都有自己的地址空间（MemorySet）。
//! 地址空间由多个连续的映射区域（MapArea）组成，每个区域有相同的权限。
//!
//! 内核地址空间布局：
//! - 恒等映射（identical mapping）：物理地址 = 虚拟地址
//!   用于内核代码段、数据段、设备 MMIO 区域
//! - 好处：切换页表后，内核代码继续可以用物理地址访问内存
//!
//! 用户地址空间布局：
//! - ELF 各段：从 0x10000 开始，按 ELF 文件指定的地址
//! - 用户栈：Trampoline 下方
//! - TrapContext 页：用户栈下方（保存中断上下文）
//! - Trampoline 页：最高虚拟地址（内核和用户共享此物理页）

use super::address::{PhysAddr, PhysPageNum, VirtAddr, VirtPageNum, VPNRange};
use super::frame_allocator::{frame_alloc, FrameTracker};
use super::page_table::{PTEFlags, PageTable, PageTableEntry};
use crate::config::{
    MEMORY_END, PAGE_SIZE, TRAMPOLINE, TRAP_CONTEXT, USER_STACK_SIZE, KERNEL_STACK_SIZE,
    VIRTIO0,
};
use alloc::collections::BTreeMap;
use alloc::sync::Arc;
use alloc::vec::Vec;
use bitflags::bitflags;
use spin::{Lazy, Mutex};
use riscv::register::satp;

bitflags! {
    /// 映射区域的权限标志（对外接口，更简洁）
    pub struct MapPermission: u8 {
        const R = 1 << 1; // 可读
        const W = 1 << 2; // 可写
        const X = 1 << 3; // 可执行
        const U = 1 << 4; // 用户态可访问
    }
}

/// 内存映射类型
#[derive(Copy, Clone, PartialEq, Debug)]
pub enum MapType {
    /// 恒等映射：虚拟地址 = 物理地址（用于内核）
    Identical,
    /// 帧映射：为每个虚拟页分配独立的物理帧（用于用户进程）
    Framed,
}

/// 连续的内存映射区域
///
/// 一个 MapArea 代表一段连续的虚拟地址范围，所有页使用相同的权限和映射类型。
pub struct MapArea {
    /// 虚拟页号范围（左闭右开）
    pub vpn_range: VPNRange,
    /// Framed 映射时，记录每个虚拟页对应的物理帧（用于 RAII 释放）
    data_frames: BTreeMap<VirtPageNum, FrameTracker>,
    map_type: MapType,
    map_perm: MapPermission,
}

impl MapArea {
    pub fn new(start_va: VirtAddr, end_va: VirtAddr, map_type: MapType, map_perm: MapPermission) -> Self {
        Self {
            vpn_range: VPNRange::new(start_va.floor(), end_va.ceil()),
            data_frames: BTreeMap::new(),
            map_type,
            map_perm,
        }
    }

    /// 将本区域的所有页映射到页表中
    pub fn map(&mut self, page_table: &mut PageTable) {
        for vpn in self.vpn_range {
            self.map_one(page_table, vpn);
        }
    }

    /// 解除本区域的所有页的映射
    pub fn unmap(&mut self, page_table: &mut PageTable) {
        for vpn in self.vpn_range {
            self.unmap_one(page_table, vpn);
        }
    }

    /// 映射单个页
    fn map_one(&mut self, page_table: &mut PageTable, vpn: VirtPageNum) {
        let ppn: PhysPageNum;
        match self.map_type {
            MapType::Identical => {
                // 恒等映射：虚拟页号就是物理页号
                ppn = PhysPageNum(vpn.0);
            }
            MapType::Framed => {
                // 帧映射：分配新的物理帧
                let frame = frame_alloc().expect("物理帧不足！");
                ppn = frame.ppn;
                self.data_frames.insert(vpn, frame);
            }
        }
        let pte_flags = PTEFlags::from_bits(self.map_perm.bits()).unwrap();
        page_table.map(vpn, ppn, pte_flags);
    }

    /// 解除单个页的映射
    fn unmap_one(&mut self, page_table: &mut PageTable, vpn: VirtPageNum) {
        if self.map_type == MapType::Framed {
            self.data_frames.remove(&vpn); // Drop FrameTracker，自动释放物理帧
        }
        page_table.unmap(vpn);
    }

    /// 将数据复制到此映射区域（用于加载 ELF 段数据）
    pub fn copy_data(&mut self, page_table: &mut PageTable, data: &[u8]) {
        assert_eq!(self.map_type, MapType::Framed);
        let mut start: usize = 0;
        let mut current_vpn = self.vpn_range.get_start();
        let len = data.len();
        loop {
            let src = &data[start..len.min(start + PAGE_SIZE)];
            let dst = &mut page_table.translate(current_vpn).unwrap().ppn().get_bytes_array()[..src.len()];
            dst.copy_from_slice(src);
            start += PAGE_SIZE;
            if start >= len { break; }
            current_vpn.0 += 1;
        }
    }
}

/// 地址空间（页表 + 所有映射区域的集合）
pub struct MemorySet {
    pub page_table: PageTable,
    areas: Vec<MapArea>,
}

impl MemorySet {
    pub fn new_bare() -> Self {
        Self { page_table: PageTable::new(), areas: Vec::new() }
    }

    pub fn token(&self) -> usize {
        self.page_table.token()
    }

    /// 激活此地址空间（将页表写入 satp 并刷新 TLB）
    pub fn activate(&self) {
        let satp = self.page_table.token();
        unsafe {
            satp::write(satp);
            // sfence.vma 指令：刷新 TLB，确保新的页表立即生效
            core::arch::asm!("sfence.vma");
        }
    }

    /// 插入一个已分配物理帧的映射区域（用于内核栈）
    pub fn insert_framed_area(&mut self, start_va: VirtAddr, end_va: VirtAddr, permission: MapPermission) {
        self.push(MapArea::new(start_va, end_va, MapType::Framed, permission), None);
        // 刷新 TLB，使新增的内核页表映射立即对 CPU 可见
        unsafe { core::arch::asm!("sfence.vma", options(nostack)); }
    }

    fn push(&mut self, mut map_area: MapArea, data: Option<&[u8]>) {
        map_area.map(&mut self.page_table);
        if let Some(data) = data {
            map_area.copy_data(&mut self.page_table, data);
        }
        self.areas.push(map_area);
    }

    /// 创建内核地址空间
    ///
    /// 内核地址空间使用恒等映射，将物理地址空间 1:1 映射到相同的虚拟地址。
    /// 这样内核代码可以用物理地址直接访问内存，简化实现。
    ///
    /// 内核各段权限：
    /// - .text: R+X（可读可执行，不可写）
    /// - .rodata: R（只读）
    /// - .data/.bss: R+W（可读可写，不可执行）
    pub fn new_kernel() -> Self {
        let mut memory_set = Self::new_bare();

        // 映射 Trampoline 页（内核和用户共享的 trap 代码）
        memory_set.map_trampoline();

        // 获取链接脚本中定义的各段地址
        extern "C" {
            fn stext(); fn etext();
            fn srodata(); fn erodata();
            fn sdata(); fn edata();
            fn sbss(); fn ebss();
            fn ekernel();
        }

        println!("[kernel] .text   [{:#x}, {:#x})", stext as usize, etext as usize);
        println!("[kernel] .rodata [{:#x}, {:#x})", srodata as usize, erodata as usize);
        println!("[kernel] .data   [{:#x}, {:#x})", sdata as usize, edata as usize);
        println!("[kernel] .bss    [{:#x}, {:#x})", sbss as usize, ebss as usize);

        // 代码段：可读 + 可执行
        memory_set.push(MapArea::new(
            (stext as usize).into(), (etext as usize).into(),
            MapType::Identical, MapPermission::R | MapPermission::X,
        ), None);

        // 只读数据段：仅可读
        memory_set.push(MapArea::new(
            (srodata as usize).into(), (erodata as usize).into(),
            MapType::Identical, MapPermission::R,
        ), None);

        // 数据段：可读 + 可写
        memory_set.push(MapArea::new(
            (sdata as usize).into(), (edata as usize).into(),
            MapType::Identical, MapPermission::R | MapPermission::W,
        ), None);

        // BSS 段：可读 + 可写
        memory_set.push(MapArea::new(
            (sbss as usize).into(), (ebss as usize).into(),
            MapType::Identical, MapPermission::R | MapPermission::W,
        ), None);

        // 内核结束后的剩余物理内存（用于页表/帧分配器）
        memory_set.push(MapArea::new(
            (ekernel as usize).into(), MEMORY_END.into(),
            MapType::Identical, MapPermission::R | MapPermission::W,
        ), None);

        // virtio-mmio 设备区域（恒等映射，让内核能访问设备寄存器）
        memory_set.push(MapArea::new(
            VIRTIO0.into(), (VIRTIO0 + PAGE_SIZE).into(),
            MapType::Identical, MapPermission::R | MapPermission::W,
        ), None);

        memory_set
    }

    /// 从 ELF 文件创建用户地址空间
    ///
    /// 解析 ELF 程序头（Program Headers），将各个 PT_LOAD 段映射到用户地址空间。
    /// 同时分配用户栈和 TrapContext 页。
    ///
    /// 返回：(地址空间, 用户栈顶地址, 程序入口点)
    pub fn from_elf(elf_data: &[u8]) -> (Self, usize, usize) {
        let mut memory_set = Self::new_bare();
        memory_set.map_trampoline();

        // 解析 ELF 文件头
        let elf = xmas_elf::ElfFile::new(elf_data).expect("无效的 ELF 文件");
        let elf_header = elf.header;
        
        // 验证 ELF magic number（0x7f 'E' 'L' 'F'）
        let magic = elf_header.pt1.magic;
        assert_eq!(magic, [0x7f, 0x45, 0x4c, 0x46], "无效的 ELF magic！");

        // 找出所有 PT_LOAD 段的最大虚拟地址（用于确定用户栈的起始位置）
        let ph_count = elf_header.pt2.ph_count();
        let mut max_end_vpn = VirtPageNum(0);

        // 遍历并映射所有可加载段（PT_LOAD）
        for i in 0..ph_count {
            let ph = elf.program_header(i).unwrap();
            if ph.get_type().unwrap() == xmas_elf::program::Type::Load {
                let start_va: VirtAddr = (ph.virtual_addr() as usize).into();
                let end_va: VirtAddr = ((ph.virtual_addr() + ph.mem_size()) as usize).into();

                // 根据 ELF 段的权限设置映射权限
                let mut map_perm = MapPermission::U; // 用户态可访问
                let ph_flags = ph.flags();
                if ph_flags.is_read() { map_perm |= MapPermission::R; }
                if ph_flags.is_write() { map_perm |= MapPermission::W; }
                if ph_flags.is_execute() { map_perm |= MapPermission::X; }

                let map_area = MapArea::new(start_va, end_va, MapType::Framed, map_perm);
                max_end_vpn = map_area.vpn_range.get_end();

                // 将 ELF 段数据复制到新分配的物理帧中
                memory_set.push(
                    map_area,
                    Some(&elf_data[ph.offset() as usize..(ph.offset() + ph.file_size()) as usize]),
                );
            }
        }

        // 分配用户栈（在 ELF 段最高地址的上方，留一个保护页）
        let max_end_va: VirtAddr = max_end_vpn.into();
        let mut user_stack_bottom: usize = max_end_va.into();
        user_stack_bottom += PAGE_SIZE; // 保护页（访问会触发 page fault）

        let user_stack_top = user_stack_bottom + USER_STACK_SIZE;
        memory_set.push(MapArea::new(
            user_stack_bottom.into(),
            user_stack_top.into(),
            MapType::Framed,
            MapPermission::R | MapPermission::W | MapPermission::U,
        ), None);

        // 分配 TrapContext 页（供 trap 处理使用）
        memory_set.push(MapArea::new(
            TRAP_CONTEXT.into(),
            TRAMPOLINE.into(),
            MapType::Framed,
            MapPermission::R | MapPermission::W,
        ), None);

        (
            memory_set,
            user_stack_top,
            elf.header.pt2.entry_point() as usize,
        )
    }

    /// 映射 Trampoline 页
    ///
    /// Trampoline 是一段特殊代码，放在用户和内核地址空间的相同虚拟地址（最高页）。
    /// 用途：在 trap 入口时，切换页表之前/之后的那一小段代码必须在两个地址空间都可访问。
    fn map_trampoline(&mut self) {
        extern "C" { fn strampoline(); }
        self.page_table.map(
            VirtAddr::from(TRAMPOLINE).floor(),
            PhysAddr::from(strampoline as usize).floor(),
            PTEFlags::R | PTEFlags::X,
        );
    }

    /// 将数据复制到用户地址空间的某个地址（用于传递参数）
    pub fn translate(&self, vpn: VirtPageNum) -> Option<PageTableEntry> {
        self.page_table.translate(vpn)
    }

    /// 克隆地址空间（用于 fork 系统调用）
    ///
    /// 将所有 Framed 区域的数据逐页复制到新的物理帧中（写时复制的简化版本）。
    pub fn from_existed_user(user_space: &MemorySet) -> MemorySet {
        let mut memory_set = Self::new_bare();
        memory_set.map_trampoline();
        for area in user_space.areas.iter() {
            let new_area = MapArea::new(
                area.vpn_range.get_start().into(),
                area.vpn_range.get_end().into(),
                area.map_type,
                MapPermission::from_bits(area.map_perm.bits()).unwrap(),
            );
            memory_set.push(new_area, None);
            // 逐页复制数据
            for vpn in area.vpn_range {
                let src_ppn = user_space.translate(vpn).unwrap().ppn();
                let dst_ppn = memory_set.translate(vpn).unwrap().ppn();
                dst_ppn.get_bytes_array().copy_from_slice(src_ppn.get_bytes_array());
            }
        }
        memory_set
    }

    pub fn recycle_data_pages(&mut self) {
        self.areas.clear();
    }

    /// 移除以指定虚拟页号开始的映射区域（用于内核栈释放）
    pub fn remove_area_with_start_vpn(&mut self, start_vpn: VirtPageNum) {
        if let Some(idx) = self.areas.iter().position(|area| area.vpn_range.get_start() == start_vpn) {
            // 先从页表中取消映射，再从 areas 列表中删除
            // 如果只删除列表而不取消页表映射，下次复用同一 VPN 范围时会 panic "已映射"
            let mut area = self.areas.remove(idx);
            area.unmap(&mut self.page_table);
            // 刷新 TLB，确保 CPU 不再使用已删除映射的陈旧 TLB 条目
            // 如果不刷新，下次使用同一 VPN 的进程可能访问旧的物理帧（已释放）
            unsafe { core::arch::asm!("sfence.vma", options(nostack)); }
        }
    }
}

/// 全局内核地址空间（使用 Lazy + Mutex 实现线程安全的延迟初始化）
pub static KERNEL_SPACE: Lazy<Mutex<MemorySet>> = Lazy::new(|| {
    Mutex::new(MemorySet::new_kernel())
});

/// 获取内核地址空间的 token（satp 值）
pub fn kernel_token() -> usize {
    KERNEL_SPACE.lock().token()
}

/// 为每个内核栈分配独立的地址空间区域
///
/// 内核栈布局（从上到下）：
/// TRAMPOLINE - (pid+1)*(KERNEL_STACK_SIZE + PAGE_SIZE) : 保护页（不映射）
///                                                      : 内核栈（KERNEL_STACK_SIZE）
pub fn kernel_stack_position(app_id: usize) -> (usize, usize) {
    let top = TRAMPOLINE - app_id * (KERNEL_STACK_SIZE + PAGE_SIZE);
    let bottom = top - KERNEL_STACK_SIZE;
    (bottom, top)
}

// 需要 xmas-elf 来解析 ELF 文件，添加到 Cargo.toml
// 这里使用一个简单的内联解析（避免额外依赖）
mod xmas_elf {
    // 使用外部 xmas-elf crate（需要在 Cargo.toml 中声明）
    pub use ::xmas_elf::*;
}
