//! SimpleFS 磁盘镜像创建工具（mkfs）
//!
//! 功能：读取用户程序 ELF 文件，按 SimpleFS 格式写入 disk.img
//!
//! SimpleFS 磁盘布局：
//! ┌─────────────────────────────────────────────────────┐
//! │  Block 0: SuperBlock（魔数、各区域大小）              │
//! │  Block 1: Inode Bitmap（哪些 inode 槽已使用）         │
//! │  Block 2~N: Inode Area（DiskInode 数组）             │
//! │  Block N+1: Data Bitmap（哪些数据块已使用）           │
//! │  Block N+2 起: Data Blocks（文件内容）               │
//! └─────────────────────────────────────────────────────┘
//!
//! 用法：
//!   mkfs disk.img file1 file2 ...
//!   其中每个文件使用文件名（不含路径）作为 SimpleFS 中的文件名

use std::fs::{self, File};
use std::io::{Read, Write, Seek, SeekFrom};
use std::path::Path;

/// 块大小（字节）：与内核 layout.rs 保持一致
const BLOCK_SIZE: usize = 4096;
/// 文件名最大长度
const MAX_NAME_LEN: usize = 27;
/// inode 直接块指针数
const INODE_DIRECT: usize = 12;
/// 最大 inode 数量
const INODE_COUNT: usize = 128;

/// 磁盘文件系统魔数
const FS_MAGIC: u32 = 0x53_69_6D_70; // "Simp"

/// 超块结构（与内核 layout.rs 完全一致）
#[repr(C)]
struct SuperBlock {
    magic: u32,
    total_blocks: u32,
    inode_bitmap_blocks: u32,
    inode_area_blocks: u32,
    data_bitmap_blocks: u32,
    data_area_blocks: u32,
}

/// 磁盘 inode（与内核 layout.rs 完全一致）
#[repr(C)]
#[derive(Clone, Copy)]
struct DiskInode {
    size: u32,
    direct: [u32; INODE_DIRECT],
    name: [u8; MAX_NAME_LEN],
    valid: u8,
}

/// 未分配块哨兵（与 kernel/fs/layout.rs 的 INVALID_BLOCK 保持一致）
const INVALID_BLOCK: u32 = u32::MAX;

impl DiskInode {
    fn new() -> Self {
        // direct 初始化为 INVALID_BLOCK(u32::MAX)，与内核哨兵值一致
        // 避免与合法的块 0 冲突
        Self { size: 0, direct: [INVALID_BLOCK; INODE_DIRECT], name: [0; MAX_NAME_LEN], valid: 0 }
    }
    fn set_name(&mut self, name: &str) {
        let bytes = name.as_bytes();
        let len = bytes.len().min(MAX_NAME_LEN);
        self.name[..len].copy_from_slice(&bytes[..len]);
    }
}

/// 将结构体转为字节切片
fn as_bytes<T>(t: &T) -> &[u8] {
    unsafe { std::slice::from_raw_parts(t as *const T as *const u8, std::mem::size_of::<T>()) }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 2 {
        eprintln!("用法: {} <disk.img> [file1 file2 ...]", args[0]);
        eprintln!("示例: {} disk.img hello test_basic shell", args[0]);
        std::process::exit(1);
    }

    let disk_path = &args[1];
    let files: Vec<&str> = args[2..].iter().map(|s| s.as_str()).collect();

    println!("[mkfs] 创建 SimpleFS 磁盘镜像: {}", disk_path);
    println!("[mkfs] 待写入文件: {:?}", files);

    // 计算磁盘布局
    let inode_bitmap_blocks = 1;
    let inodes_per_block = BLOCK_SIZE / std::mem::size_of::<DiskInode>();
    let inode_area_blocks = (INODE_COUNT + inodes_per_block - 1) / inodes_per_block;
    let data_bitmap_blocks = 1;
    let data_area_blocks = 4096; // 4096 块 = 2 MB 数据区

    let total_blocks = 1 + inode_bitmap_blocks + inode_area_blocks + data_bitmap_blocks + data_area_blocks;

    println!("[mkfs] 磁盘布局:");
    println!("  超块:        1 块 (Block 0)");
    println!("  inode 位图:  {} 块 (Block 1)", inode_bitmap_blocks);
    println!("  inode 区域:  {} 块 (Block 2~{})", inode_area_blocks, 1 + inode_area_blocks);
    println!("  数据位图:    {} 块", data_bitmap_blocks);
    println!("  数据区域:    {} 块", data_area_blocks);
    println!("  总计:        {} 块 = {} KB", total_blocks, total_blocks * BLOCK_SIZE / 1024);

    // 创建全零磁盘镜像
    let disk_size = total_blocks * BLOCK_SIZE;
    let mut disk = vec![0u8; disk_size];

    // 写入超块
    let sb = SuperBlock {
        magic: FS_MAGIC,
        total_blocks: total_blocks as u32,
        inode_bitmap_blocks: inode_bitmap_blocks as u32,
        inode_area_blocks: inode_area_blocks as u32,
        data_bitmap_blocks: data_bitmap_blocks as u32,
        data_area_blocks: data_area_blocks as u32,
    };
    let sb_bytes = as_bytes(&sb);
    disk[..sb_bytes.len()].copy_from_slice(sb_bytes);

    // 区域起始位置
    let inode_bitmap_start = 1;
    let inode_area_start = inode_bitmap_start + inode_bitmap_blocks;
    let data_bitmap_start = inode_area_start + inode_area_blocks;
    let data_area_start = data_bitmap_start + data_bitmap_blocks;

    // 追踪已使用的 inode 数量和数据块数量
    let mut next_inode: usize = 0;
    let mut next_data_block: usize = 0;

    // 将每个文件写入磁盘
    for file_path in &files {
        let path = Path::new(file_path);

        // 读取文件内容
        let mut file_data = Vec::new();
        match File::open(file_path) {
            Ok(mut f) => { f.read_to_end(&mut file_data).unwrap(); }
            Err(e) => {
                eprintln!("[mkfs] 警告: 无法读取文件 {}: {}", file_path, e);
                continue;
            }
        }

        // 获取文件名（去掉路径前缀和 _stripped 后缀）
        let raw_name = path.file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(file_path);
        // 去掉 _stripped 后缀（如果有）
        let file_name = raw_name.strip_suffix("_stripped").unwrap_or(raw_name);

        let file_size = file_data.len();
        let blocks_needed = (file_size + BLOCK_SIZE - 1) / BLOCK_SIZE;

        if blocks_needed > INODE_DIRECT {
            eprintln!("[mkfs] 警告: {} 太大（需要 {} 块，最多 {} 块），跳过",
                file_name, blocks_needed, INODE_DIRECT);
            continue;
        }

        if next_inode >= INODE_COUNT {
            eprintln!("[mkfs] 错误: inode 数量已满");
            break;
        }

        println!("[mkfs] 写入 '{}' ({} 字节, {} 块)", file_name, file_size, blocks_needed);

        // 创建 inode
        let mut inode = DiskInode::new();
        inode.size = file_size as u32;
        inode.valid = 1;
        inode.set_name(file_name);

        // 为每个数据块分配空间并写入数据
        for block_idx in 0..blocks_needed {
            let data_block_id = next_data_block;
            next_data_block += 1;

            // 设置 inode 的直接块指针
            inode.direct[block_idx] = data_block_id as u32;

            // 写入数据到对应的数据块
            let start = block_idx * BLOCK_SIZE;
            let end = (start + BLOCK_SIZE).min(file_size);
            let block_offset = (data_area_start + data_block_id) * BLOCK_SIZE;
            let data_slice = &file_data[start..end];
            disk[block_offset..block_offset + data_slice.len()].copy_from_slice(data_slice);

            // 更新数据位图
            let bitmap_offset = data_bitmap_start * BLOCK_SIZE + data_block_id / 8;
            let bit_pos = data_block_id % 8;
            disk[bitmap_offset] |= 1 << bit_pos;
        }

        // 将 inode 写入 inode 区域
        let inode_id = next_inode;
        next_inode += 1;

        let inode_block = inode_area_start + inode_id / inodes_per_block;
        let inode_offset = inode_block * BLOCK_SIZE
            + (inode_id % inodes_per_block) * std::mem::size_of::<DiskInode>();
        let inode_bytes = as_bytes(&inode);
        disk[inode_offset..inode_offset + inode_bytes.len()].copy_from_slice(inode_bytes);

        // 更新 inode 位图
        let ibmap_offset = inode_bitmap_start * BLOCK_SIZE + inode_id / 8;
        let ibit_pos = inode_id % 8;
        disk[ibmap_offset] |= 1 << ibit_pos;
    }

    // 将磁盘镜像写入文件
    fs::write(disk_path, &disk).expect("无法写入磁盘镜像文件");

    println!("[mkfs] 完成! 磁盘镜像 '{}' 已创建", disk_path);
    println!("[mkfs] 共写入 {} 个文件", next_inode);
}
