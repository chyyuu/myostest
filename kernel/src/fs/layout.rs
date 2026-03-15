//! SimpleFS 磁盘布局（T08 实现）
/// 块大小（字节）：使用 4KB 块，与内存页大小对齐，单文件最大 12*4KB=48KB
pub const BLOCK_SIZE: usize = 4096;
/// 文件名最大长度
pub const MAX_NAME_LEN: usize = 27;
/// 每个 inode 的直接块指针数量
pub const INODE_DIRECT_COUNT: usize = 12;
/// 磁盘 inode 数量上限
pub const INODE_COUNT: usize = 128;
/// 数据块数量
pub const DATA_BLOCK_COUNT: usize = 4096;
/// 未分配块的哨兵值（u32::MAX 表示"无效/未分配"，避免与合法的块0冲突）
pub const INVALID_BLOCK: u32 = u32::MAX;

/// 超块（位于磁盘第0块）
#[repr(C)]
pub struct SuperBlock {
    pub magic: u32,          // 魔数：0x53696D70 ("Simp")
    pub total_blocks: u32,   // 磁盘总块数
    pub inode_bitmap_blocks: u32,
    pub inode_area_blocks: u32,
    pub data_bitmap_blocks: u32,
    pub data_area_blocks: u32,
}

pub const FS_MAGIC: u32 = 0x53_69_6D_70;

impl SuperBlock {
    pub fn is_valid(&self) -> bool { self.magic == FS_MAGIC }
}

/// 磁盘 inode（存储文件元数据）
#[repr(C)]
#[derive(Clone, Copy)]
pub struct DiskInode {
    pub size: u32,                          // 文件大小（字节）
    pub direct: [u32; INODE_DIRECT_COUNT],  // 直接块指针（最多12块 = 6KB）
    pub name: [u8; MAX_NAME_LEN],           // 文件名（null 结尾）
    pub valid: u8,                          // 1=有效，0=已删除
}

impl DiskInode {
    pub fn new() -> Self {
        Self {
            size: 0,
            direct: [INVALID_BLOCK; INODE_DIRECT_COUNT],
            name: [0; MAX_NAME_LEN],
            valid: 0,
        }
    }
    pub fn get_name(&self) -> &str {
        let len = self.name.iter().position(|&c| c == 0).unwrap_or(MAX_NAME_LEN);
        core::str::from_utf8(&self.name[..len]).unwrap_or("")
    }
    pub fn set_name(&mut self, name: &str) {
        let bytes = name.as_bytes();
        let len = bytes.len().min(MAX_NAME_LEN);
        self.name[..len].copy_from_slice(&bytes[..len]);
    }
    /// 计算文件占用的数据块数量
    pub fn data_blocks(&self) -> usize {
        ((self.size as usize + BLOCK_SIZE - 1) / BLOCK_SIZE).min(INODE_DIRECT_COUNT)
    }
}
