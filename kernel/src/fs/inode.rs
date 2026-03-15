//! 文件系统 inode 管理（T08 实现）
use super::layout::{SuperBlock, DiskInode, BLOCK_SIZE, INODE_COUNT, DATA_BLOCK_COUNT, FS_MAGIC, INVALID_BLOCK};
use super::bitmap::Bitmap;
use super::vfs::OSInode;
use super::{BlockDevice, OpenFlags};
use crate::drivers::BLOCK_DEVICE;
use alloc::sync::Arc;
use alloc::vec::Vec;
use alloc::string::String;
use spin::{Lazy, Mutex};

/// 文件系统布局常量
const SUPER_BLOCK_ID: usize = 0;
const INODE_BITMAP_START: usize = 1;
const INODE_BITMAP_BLOCKS: usize = 1; // 1块位图支持 512*8=4096 个inode，足够用
const INODE_AREA_START: usize = INODE_BITMAP_START + INODE_BITMAP_BLOCKS; // 2
/// 每块能放多少个 DiskInode？
const INODES_PER_BLOCK: usize = BLOCK_SIZE / core::mem::size_of::<DiskInode>();
const INODE_AREA_BLOCKS: usize = (INODE_COUNT + INODES_PER_BLOCK - 1) / INODES_PER_BLOCK;
const DATA_BITMAP_START: usize = INODE_AREA_START + INODE_AREA_BLOCKS;
const DATA_BITMAP_BLOCKS: usize = 1;
const DATA_AREA_START: usize = DATA_BITMAP_START + DATA_BITMAP_BLOCKS;

/// 简单文件系统的内核态管理器
pub struct SimpleFS {
    pub block_device: Arc<dyn BlockDevice>,
    inode_bitmap: Bitmap,
    data_bitmap: Bitmap,
}

impl SimpleFS {
    /// 挂载一个已格式化的磁盘
    pub fn open(block_device: Arc<dyn BlockDevice>) -> Arc<Mutex<Self>> {
        // 读取超块验证
        let mut buf = [0u8; BLOCK_SIZE];
        block_device.read_block(SUPER_BLOCK_ID, &mut buf);
        let sb: &SuperBlock = unsafe { &*(buf.as_ptr() as *const SuperBlock) };
        if !sb.is_valid() {
            panic!("SimpleFS: 无效的文件系统（magic不匹配）\n  期望: {:#x}, 实际: {:#x}", FS_MAGIC, sb.magic);
        }
        Arc::new(Mutex::new(Self {
            block_device,
            inode_bitmap: Bitmap::new(INODE_BITMAP_START, INODE_BITMAP_BLOCKS),
            data_bitmap: Bitmap::new(DATA_BITMAP_START, DATA_BITMAP_BLOCKS),
        }))
    }

    /// 根据 inode 编号读取 DiskInode
    pub fn read_inode(&self, inode_id: usize) -> DiskInode {
        let block_id = INODE_AREA_START + inode_id / INODES_PER_BLOCK;
        let offset = (inode_id % INODES_PER_BLOCK) * core::mem::size_of::<DiskInode>();
        let mut buf = [0u8; BLOCK_SIZE];
        self.block_device.read_block(block_id, &mut buf);
        unsafe { *(buf.as_ptr().add(offset) as *const DiskInode) }
    }

    /// 写入 DiskInode
    pub fn write_inode(&self, inode_id: usize, inode: &DiskInode) {
        let block_id = INODE_AREA_START + inode_id / INODES_PER_BLOCK;
        let offset = (inode_id % INODES_PER_BLOCK) * core::mem::size_of::<DiskInode>();
        let mut buf = [0u8; BLOCK_SIZE];
        self.block_device.read_block(block_id, &mut buf);
        unsafe {
            let dst = buf.as_mut_ptr().add(offset) as *mut DiskInode;
            *dst = *inode;
        }
        self.block_device.write_block(block_id, &buf);
    }

    /// 根据文件名查找 inode 编号
    pub fn find(&self, name: &str) -> Option<usize> {
        for i in 0..INODE_COUNT {
            let inode = self.read_inode(i);
            if inode.valid == 1 && inode.get_name() == name {
                return Some(i);
            }
        }
        None
    }

    /// 列出所有有效文件的名称和大小
    pub fn list_files(&self) -> Vec<(String, u32)> {
        let mut result = Vec::new();
        for i in 0..INODE_COUNT {
            let inode = self.read_inode(i);
            if inode.valid == 1 {
                result.push((String::from(inode.get_name()), inode.size));
            }
        }
        result
    }

    /// 读取文件数据
    pub fn read_at(&self, inode_id: usize, offset: usize, buf: &mut [u8]) -> usize {
        let inode = self.read_inode(inode_id);
        let size = inode.size as usize;
        if offset >= size { return 0; }
        let end = (offset + buf.len()).min(size);
        let mut read_size = 0;
        let mut current = offset;
        while current < end {
            let block_idx = current / BLOCK_SIZE;
            let block_offset = current % BLOCK_SIZE;
            // 使用 INVALID_BLOCK(u32::MAX) 作为哨兵，0 是合法的第一个数据块 ID
            if block_idx >= inode.direct.len() || inode.direct[block_idx] == INVALID_BLOCK { break; }
            let block_id = inode.direct[block_idx] as usize;
            let mut block_buf = [0u8; BLOCK_SIZE];
            self.block_device.read_block(DATA_AREA_START + block_id, &mut block_buf);
            let to_read = (BLOCK_SIZE - block_offset).min(end - current);
            buf[read_size..read_size + to_read].copy_from_slice(&block_buf[block_offset..block_offset + to_read]);
            read_size += to_read;
            current += to_read;
        }
        read_size
    }

    /// 写入文件数据（追加）
    pub fn write_at(&mut self, inode_id: usize, offset: usize, buf: &[u8]) -> usize {
        let mut inode = self.read_inode(inode_id);
        let mut written = 0;
        let mut current = offset;
        while written < buf.len() {
            let block_idx = current / BLOCK_SIZE;
            if block_idx >= INODES_PER_BLOCK { break; }
            // 需要分配新块？(INVALID_BLOCK 表示未分配)
            if inode.direct[block_idx] == INVALID_BLOCK {
                let new_block = self.data_bitmap.alloc(&self.block_device).expect("数据块耗尽");
                inode.direct[block_idx] = new_block as u32;
            }
            let block_id = inode.direct[block_idx] as usize;
            let block_offset = current % BLOCK_SIZE;
            let mut block_buf = [0u8; BLOCK_SIZE];
            self.block_device.read_block(DATA_AREA_START + block_id, &mut block_buf);
            let to_write = (BLOCK_SIZE - block_offset).min(buf.len() - written);
            block_buf[block_offset..block_offset + to_write].copy_from_slice(&buf[written..written + to_write]);
            self.block_device.write_block(DATA_AREA_START + block_id, &block_buf);
            written += to_write;
            current += to_write;
        }
        inode.size = (offset + written) as u32;
        self.write_inode(inode_id, &inode);
        written
    }
}

/// 全局文件系统实例
static FS: Lazy<Arc<Mutex<SimpleFS>>> = Lazy::new(|| {
    SimpleFS::open(BLOCK_DEVICE.clone())
});

/// 初始化文件系统
pub fn init_fs() {
    let _ = &*FS;
}

/// 列出所有文件
pub fn list_files() {
    let fs = FS.lock();
    let files = fs.list_files();
    if files.is_empty() {
        println!("  (磁盘为空)");
    } else {
        for (name, size) in files {
            println!("  {} ({} 字节)", name, size);
        }
    }
}

/// 打开文件（返回 OSInode）
pub fn open_file(name: &str, flags: OpenFlags) -> Option<Arc<OSInode>> {
    let fs = FS.lock();
    let (readable, writable) = flags.read_write();
    if let Some(inode_id) = fs.find(name) {
        Some(Arc::new(OSInode::new(readable, writable, inode_id, FS.clone())))
    } else if flags.contains(OpenFlags::CREATE) {
        // 创建新文件（暂不实现，留给扩展）
        None
    } else {
        None
    }
}

/// 获取文件系统的全局引用（供驱动层使用）
pub fn get_fs() -> Arc<Mutex<SimpleFS>> {
    FS.clone()
}
