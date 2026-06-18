use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec::Vec;
use alloc::vec;
use alloc::sync::Arc;
use spin::Mutex;

use super::vfs::{
    FileSystem, FileSystemType, FileSystemStats, Inode, FileType, FileMetadata,
    FilePermissions, DirEntry, FileOffset,
};
use crate::{KernelResult, KernelError};

const FAT32_SIGNATURE: &[u8; 8] = b"MSDOS5.0";
const CLUSTER_SIZE: usize = 4096; // 8 sectors * 512 bytes
const SECTOR_SIZE: usize = 512;
const DISK_SIZE: usize = 512 * 1024; // 512KB RAM Disk
const TOTAL_SECTORS: u32 = (DISK_SIZE / SECTOR_SIZE) as u32; // 1024 sectors

// FAT32 Layout:
// Sector 0: BPB
// Sectors 1-31: Reserved (31 sectors)
// Sectors 32-33: FAT1 (2 sectors)
// Sectors 34-35: FAT2 (2 sectors)
// Sectors 36+: Data (contains Root Dir starting at Cluster 2)

const SECTORS_PER_FAT: u32 = 2;
const FAT1_START: u32 = 32;
const FAT2_START: u32 = 34;
const DATA_START: u32 = 36;

#[repr(C, packed)]
#[derive(Clone, Copy, Debug)]
pub struct FatDirEntry {
    pub name: [u8; 11],
    pub attr: u8,
    pub nt_res: u8,
    pub crt_time_tenth: u8,
    pub crt_time: u16,
    pub crt_date: u16,
    pub lst_acc_date: u16,
    pub fst_clus_hi: u16,
    pub wrt_time: u16,
    pub wrt_date: u16,
    pub fst_clus_lo: u16,
    pub file_size: u32,
}

impl FatDirEntry {
    fn is_lfn(&self) -> bool {
        self.attr == 0x0F
    }

    fn get_cluster(&self) -> u32 {
        ((self.fst_clus_hi as u32) << 16) | (self.fst_clus_lo as u32)
    }

    fn set_cluster(&mut self, cluster: u32) {
        self.fst_clus_hi = ((cluster >> 16) & 0xFFFF) as u16;
        self.fst_clus_lo = (cluster & 0xFFFF) as u16;
    }
}

pub struct Fat32Disk {
    data: Vec<u8>,
}

impl Fat32Disk {
    pub fn new() -> Self {
        let mut disk = Fat32Disk {
            data: vec![0u8; DISK_SIZE],
        };
        disk.format();
        disk
    }

    fn format(&mut self) {
        // Write BPB
        self.data[3..11].copy_from_slice(FAT32_SIGNATURE);
        // Bytes per sector: 512
        self.data[11..13].copy_from_slice(&512u16.to_le_bytes());
        // Sectors per cluster: 8
        self.data[13] = 8;
        // Reserved sectors: 32
        self.data[14..16].copy_from_slice(&32u16.to_le_bytes());
        // Number of FATs: 2
        self.data[16] = 2;
        // Total sectors: 8192
        self.data[32..36].copy_from_slice(&TOTAL_SECTORS.to_le_bytes());
        // Sectors per FAT: 8
        self.data[36..40].copy_from_slice(&SECTORS_PER_FAT.to_le_bytes());
        // Root cluster: 2
        self.data[44..48].copy_from_slice(&2u32.to_le_bytes());
        // Signature
        self.data[510] = 0x55;
        self.data[511] = 0xAA;

        // Initialize FAT1 & FAT2
        self.write_fat_entry(0, 0x0FFFFFF8);
        self.write_fat_entry(1, 0x0FFFFFFF);
        self.write_fat_entry(2, 0x0FFFFFFF); // Root directory EOF
    }

    fn read_sector(&self, sector: u32, buf: &mut [u8]) {
        let offset = sector as usize * SECTOR_SIZE;
        buf.copy_from_slice(&self.data[offset..offset + SECTOR_SIZE]);
    }

    fn write_sector(&mut self, sector: u32, buf: &[u8]) {
        let offset = sector as usize * SECTOR_SIZE;
        self.data[offset..offset + SECTOR_SIZE].copy_from_slice(buf);
    }

    fn read_fat_entry(&self, cluster: u32) -> u32 {
        let offset = (FAT1_START as usize * SECTOR_SIZE) + (cluster as usize * 4);
        u32::from_le_bytes([
            self.data[offset],
            self.data[offset + 1],
            self.data[offset + 2],
            self.data[offset + 3],
        ]) & 0x0FFFFFFF
    }

    fn write_fat_entry(&mut self, cluster: u32, value: u32) {
        let val_bytes = value.to_le_bytes();
        // Update FAT1
        let offset1 = (FAT1_START as usize * SECTOR_SIZE) + (cluster as usize * 4);
        self.data[offset1..offset1 + 4].copy_from_slice(&val_bytes);
        // Update FAT2
        let offset2 = (FAT2_START as usize * SECTOR_SIZE) + (cluster as usize * 4);
        self.data[offset2..offset2 + 4].copy_from_slice(&val_bytes);
    }

    fn allocate_cluster(&mut self) -> KernelResult<u32> {
        // Simple linear scan of FAT table starting at cluster 3
        let max_clusters = (DISK_SIZE - (DATA_START as usize * SECTOR_SIZE)) / CLUSTER_SIZE;
        for c in 3..max_clusters {
            if self.read_fat_entry(c as u32) == 0 {
                self.write_fat_entry(c as u32, 0x0FFFFFFF);
                // Clear the allocated cluster memory
                let start_sec = DATA_START + (c as u32 - 2) * 8;
                let zeros = [0u8; SECTOR_SIZE];
                for s in 0..8 {
                    self.write_sector(start_sec + s, &zeros);
                }
                return Ok(c as u32);
            }
        }
        Err(KernelError::OutOfMemory)
    }

    fn free_cluster_chain(&mut self, mut start_cluster: u32) {
        while start_cluster >= 2 && start_cluster < 0x0FFFFFF8 {
            let next = self.read_fat_entry(start_cluster);
            self.write_fat_entry(start_cluster, 0);
            start_cluster = next;
        }
    }
}

pub struct Fat32Volume {
    disk: Arc<Mutex<Fat32Disk>>,
}

impl Fat32Volume {
    pub fn new() -> Self {
        Fat32Volume {
            disk: Arc::new(Mutex::new(Fat32Disk::new())),
        }
    }
}

impl FileSystem for Fat32Volume {
    fn fs_type(&self) -> FileSystemType {
        FileSystemType::FAT32
    }

    fn label(&self) -> &str {
        "FAT32_RAMDISK"
    }

    fn root_inode(&self) -> Box<dyn Inode> {
        Box::new(Fat32Inode {
            disk: Arc::clone(&self.disk),
            parent_cluster: 2,
            entry_offset: 0,
            first_cluster: 2,
            name: String::from("/"),
            is_dir: true,
            size: 0,
        })
    }

    fn get_inode(&self, _ino: u64) -> KernelResult<Box<dyn Inode>> {
        Err(KernelError::FileNotFound)
    }

    fn sync(&self) -> KernelResult<()> {
        Ok(())
    }

    fn statfs(&self) -> KernelResult<FileSystemStats> {
        Ok(FileSystemStats {
            total_size: DISK_SIZE as u64,
            free_space: (DISK_SIZE - (DATA_START as usize * SECTOR_SIZE)) as u64,
            total_inodes: 1024,
            free_inodes: 1024,
            block_size: CLUSTER_SIZE as u64,
            max_name_length: 12,
        })
    }
}

pub struct Fat32Inode {
    disk: Arc<Mutex<Fat32Disk>>,
    parent_cluster: u32,
    entry_offset: usize, // byte offset in parent directory cluster chain
    first_cluster: u32,
    name: String,
    is_dir: bool,
    size: u32,
}

impl Fat32Inode {
    fn parse_8_3_name(raw: &[u8; 11]) -> String {
        let mut name = String::new();
        // Parse main part
        let mut end_main = 8;
        while end_main > 0 && raw[end_main - 1] == b' ' {
            end_main -= 1;
        }
        for i in 0..end_main {
            name.push(raw[i] as char);
        }
        // Parse extension
        let mut end_ext = 3;
        while end_ext > 0 && raw[8 + end_ext - 1] == b' ' {
            end_ext -= 1;
        }
        if end_ext > 0 {
            name.push('.');
            for i in 0..end_ext {
                name.push(raw[8 + i] as char);
            }
        }
        name.to_lowercase()
    }

    fn to_8_3_name(name: &str) -> KernelResult<[u8; 11]> {
        let mut raw = [b' '; 11];
        let mut parts = name.split('.');
        
        let main = parts.next().ok_or(KernelError::InvalidArgument)?;
        let ext = parts.next().unwrap_or("");
        
        if main.len() > 8 || ext.len() > 3 || parts.next().is_some() {
            return Err(KernelError::InvalidArgument);
        }

        let main_bytes = main.as_bytes();
        for i in 0..main_bytes.len() {
            raw[i] = main_bytes[i].to_ascii_uppercase();
        }

        let ext_bytes = ext.as_bytes();
        for i in 0..ext_bytes.len() {
            raw[8 + i] = ext_bytes[i].to_ascii_uppercase();
        }

        Ok(raw)
    }

    fn read_cluster_chain(&self, mut cluster: u32) -> Vec<u8> {
        let disk = self.disk.lock();
        let mut data = Vec::new();
        let mut sector_buf = [0u8; SECTOR_SIZE];
        
        while cluster >= 2 && cluster < 0x0FFFFFF8 {
            let start_sec = DATA_START + (cluster - 2) * 8;
            for s in 0..8 {
                disk.read_sector(start_sec + s, &mut sector_buf);
                data.extend_from_slice(&sector_buf);
            }
            cluster = disk.read_fat_entry(cluster);
        }
        data
    }

    fn write_cluster_chain(&self, mut cluster: u32, data: &[u8]) {
        let mut disk = self.disk.lock();
        let mut bytes_written = 0;
        
        while cluster >= 2 && cluster < 0x0FFFFFF8 && bytes_written < data.len() {
            let start_sec = DATA_START + (cluster - 2) * 8;
            for s in 0..8 {
                if bytes_written >= data.len() {
                    break;
                }
                let end = core::cmp::min(bytes_written + SECTOR_SIZE, data.len());
                let mut chunk = [0u8; SECTOR_SIZE];
                chunk[..end - bytes_written].copy_from_slice(&data[bytes_written..end]);
                disk.write_sector(start_sec + s, &chunk);
                bytes_written += SECTOR_SIZE;
            }
            
            let next = disk.read_fat_entry(cluster);
            if next >= 0x0FFFFFF8 && bytes_written < data.len() {
                // Grow chain!
                if let Ok(new_clus) = disk.allocate_cluster() {
                    disk.write_fat_entry(cluster, new_clus);
                    cluster = new_clus;
                } else {
                    break;
                }
            } else {
                cluster = next;
            }
        }
    }
}

impl Inode for Fat32Inode {
    fn metadata(&self) -> KernelResult<FileMetadata> {
        Ok(FileMetadata {
            inode: self.first_cluster as u64,
            file_type: if self.is_dir { FileType::Directory } else { FileType::Regular },
            size: self.size as u64,
            permissions: FilePermissions::default(),
            created: 0,
            modified: 0,
            accessed: 0,
            nlinks: 1,
            uid: 0,
            gid: 0,
        })
    }

    fn read(&self, offset: FileOffset, buffer: &mut [u8]) -> KernelResult<usize> {
        if self.is_dir {
            return Err(KernelError::AccessDenied);
        }
        if offset < 0 || offset as u32 >= self.size {
            return Ok(0);
        }

        let start = offset as usize;
        let end = core::cmp::min(start + buffer.len(), self.size as usize);
        if start >= end {
            return Ok(0);
        }

        let data = self.read_cluster_chain(self.first_cluster);
        if start < data.len() {
            let read_end = core::cmp::min(end, data.len());
            let len = read_end - start;
            buffer[..len].copy_from_slice(&data[start..read_end]);
            Ok(len)
        } else {
            Ok(0)
        }
    }

    fn write(&mut self, offset: FileOffset, data: &[u8]) -> KernelResult<usize> {
        if self.is_dir {
            return Err(KernelError::AccessDenied);
        }
        if offset < 0 {
            return Err(KernelError::InvalidArgument);
        }

        let start = offset as usize;
        let mut file_data = self.read_cluster_chain(self.first_cluster);
        
        // Resize file data buffer if offset is larger
        if start + data.len() > file_data.len() {
            file_data.resize(start + data.len(), 0);
        }
        
        file_data[start..start + data.len()].copy_from_slice(data);
        self.write_cluster_chain(self.first_cluster, &file_data);
        
        // Update size in Inode
        self.size = file_data.len() as u32;
        
        // Update directory entry in parent
        let mut parent_data = self.read_cluster_chain(self.parent_cluster);
        if self.entry_offset + 32 <= parent_data.len() {
            let entry_slice = &mut parent_data[self.entry_offset..self.entry_offset + 32];
            let size_bytes = self.size.to_le_bytes();
            entry_slice[28..32].copy_from_slice(&size_bytes);
            self.write_cluster_chain(self.parent_cluster, &parent_data);
        }

        Ok(data.len())
    }

    fn readdir(&self) -> KernelResult<Vec<DirEntry>> {
        if !self.is_dir {
            return Err(KernelError::AccessDenied);
        }

        let data = self.read_cluster_chain(self.first_cluster);
        let mut entries = Vec::new();
        let mut offset = 0;

        while offset + 32 <= data.len() {
            let entry_bytes: &[u8; 32] = unsafe {
                &*(data[offset..offset + 32].as_ptr() as *const [u8; 32])
            };
            let entry: FatDirEntry = unsafe { core::mem::transmute(*entry_bytes) };

            if entry.name[0] == 0x00 {
                break; // End of directory
            }

            if entry.name[0] != 0xE5 && !entry.is_lfn() && (entry.attr & 0x08) == 0 {
                let name = Self::parse_8_3_name(&entry.name);
                let is_directory = (entry.attr & 0x10) != 0;
                entries.push(DirEntry {
                    name,
                    inode: entry.get_cluster() as u64,
                    file_type: if is_directory { FileType::Directory } else { FileType::Regular },
                });
            }

            offset += 32;
        }

        Ok(entries)
    }

    fn lookup(&self, name: &str) -> KernelResult<Box<dyn Inode>> {
        if !self.is_dir {
            return Err(KernelError::AccessDenied);
        }

        let data = self.read_cluster_chain(self.first_cluster);
        let mut offset = 0;

        while offset + 32 <= data.len() {
            let entry_bytes: &[u8; 32] = unsafe {
                &*(data[offset..offset + 32].as_ptr() as *const [u8; 32])
            };
            let entry: FatDirEntry = unsafe { core::mem::transmute(*entry_bytes) };

            if entry.name[0] == 0x00 {
                break;
            }

            if entry.name[0] != 0xE5 && !entry.is_lfn() && (entry.attr & 0x08) == 0 {
                let entry_name = Self::parse_8_3_name(&entry.name);
                if entry_name == name {
                    let is_directory = (entry.attr & 0x10) != 0;
                    return Ok(Box::new(Fat32Inode {
                        disk: Arc::clone(&self.disk),
                        parent_cluster: self.first_cluster,
                        entry_offset: offset,
                        first_cluster: entry.get_cluster(),
                        name: String::from(name),
                        is_dir: is_directory,
                        size: entry.file_size,
                    }));
                }
            }
            offset += 32;
        }

        Err(KernelError::FileNotFound)
    }

    fn create(&mut self, name: &str, file_type: FileType) -> KernelResult<Box<dyn Inode>> {
        if !self.is_dir {
            return Err(KernelError::AccessDenied);
        }

        // Check if file already exists
        if self.lookup(name).is_ok() {
            return Err(KernelError::PageAlreadyMapped); // FileAlreadyExists error mapping
        }

        let mut parent_data = self.read_cluster_chain(self.first_cluster);
        let mut offset = 0;
        let mut entry_offset = None;

        // Find a free slot in the parent directory
        while offset + 32 <= parent_data.len() {
            let entry_name_first_byte = parent_data[offset];
            if entry_name_first_byte == 0x00 || entry_name_first_byte == 0xE5 {
                entry_offset = Some(offset);
                break;
            }
            offset += 32;
        }

        // If no slot found, expand parent directory cluster chain
        let offset_to_use = match entry_offset {
            Some(o) => o,
            None => {
                let o = parent_data.len();
                parent_data.resize(o + CLUSTER_SIZE, 0);
                o
            }
        };

        // Allocate a cluster for the new file/directory
        let mut disk = self.disk.lock();
        let new_clus = disk.allocate_cluster()?;
        drop(disk);

        // Build the FatDirEntry
        let mut entry = FatDirEntry {
            name: Self::to_8_3_name(name)?,
            attr: if file_type == FileType::Directory { 0x10 } else { 0x20 },
            nt_res: 0,
            crt_time_tenth: 0,
            crt_time: 0,
            crt_date: 0,
            lst_acc_date: 0,
            fst_clus_hi: 0,
            wrt_time: 0,
            wrt_date: 0,
            fst_clus_lo: 0,
            file_size: 0,
        };
        entry.set_cluster(new_clus);

        // Write the entry to parent directory
        let entry_bytes: [u8; 32] = unsafe { core::mem::transmute(entry) };
        parent_data[offset_to_use..offset_to_use + 32].copy_from_slice(&entry_bytes);
        self.write_cluster_chain(self.first_cluster, &parent_data);

        // If it's a directory, write standard . and .. entries
        if file_type == FileType::Directory {
            let mut dot_entry = FatDirEntry {
                name: [b'.', b' ', b' ', b' ', b' ', b' ', b' ', b' ', b' ', b' ', b' '],
                attr: 0x10,
                nt_res: 0,
                crt_time_tenth: 0,
                crt_time: 0,
                crt_date: 0,
                lst_acc_date: 0,
                fst_clus_hi: 0,
                wrt_time: 0,
                wrt_date: 0,
                fst_clus_lo: 0,
                file_size: 0,
            };
            dot_entry.set_cluster(new_clus);

            let mut dotdot_entry = FatDirEntry {
                name: [b'.', b'.', b' ', b' ', b' ', b' ', b' ', b' ', b' ', b' ', b' '],
                attr: 0x10,
                nt_res: 0,
                crt_time_tenth: 0,
                crt_time: 0,
                crt_date: 0,
                lst_acc_date: 0,
                fst_clus_hi: 0,
                wrt_time: 0,
                wrt_date: 0,
                fst_clus_lo: 0,
                file_size: 0,
            };
            dotdot_entry.set_cluster(self.first_cluster);

            let mut dir_data = vec![0u8; CLUSTER_SIZE];
            let dot_bytes: [u8; 32] = unsafe { core::mem::transmute(dot_entry) };
            let dotdot_bytes: [u8; 32] = unsafe { core::mem::transmute(dotdot_entry) };
            dir_data[0..32].copy_from_slice(&dot_bytes);
            dir_data[32..64].copy_from_slice(&dotdot_bytes);
            
            self.write_cluster_chain(new_clus, &dir_data);
        }

        Ok(Box::new(Fat32Inode {
            disk: Arc::clone(&self.disk),
            parent_cluster: self.first_cluster,
            entry_offset: offset_to_use,
            first_cluster: new_clus,
            name: String::from(name),
            is_dir: file_type == FileType::Directory,
            size: 0,
        }))
    }

    fn unlink(&mut self, name: &str) -> KernelResult<()> {
        if !self.is_dir {
            return Err(KernelError::AccessDenied);
        }

        let mut parent_data = self.read_cluster_chain(self.first_cluster);
        let mut offset = 0;
        let mut entry_found = None;

        while offset + 32 <= parent_data.len() {
            let entry_name_first_byte = parent_data[offset];
            if entry_name_first_byte == 0x00 {
                break;
            }
            if entry_name_first_byte != 0xE5 {
                let entry_bytes: &[u8; 32] = unsafe {
                    &*(parent_data[offset..offset + 32].as_ptr() as *const [u8; 32])
                };
                let entry: FatDirEntry = unsafe { core::mem::transmute(*entry_bytes) };
                let entry_name = Self::parse_8_3_name(&entry.name);
                if entry_name == name {
                    entry_found = Some((offset, entry));
                    break;
                }
            }
            offset += 32;
        }

        if let Some((off, entry)) = entry_found {
            // Free cluster chain of the file
            let file_cluster = entry.get_cluster();
            let mut disk = self.disk.lock();
            disk.free_cluster_chain(file_cluster);
            drop(disk);

            // Mark directory entry as deleted
            parent_data[off] = 0xE5;
            self.write_cluster_chain(self.first_cluster, &parent_data);
            Ok(())
        } else {
            Err(KernelError::FileNotFound)
        }
    }

    fn truncate(&mut self, size: u64) -> KernelResult<()> {
        if self.is_dir {
            return Err(KernelError::AccessDenied);
        }
        
        let mut file_data = self.read_cluster_chain(self.first_cluster);
        file_data.resize(size as usize, 0);
        self.write_cluster_chain(self.first_cluster, &file_data);
        
        self.size = size as u32;
        
        // Update size in parent directory
        let mut parent_data = self.read_cluster_chain(self.parent_cluster);
        if self.entry_offset + 32 <= parent_data.len() {
            let entry_slice = &mut parent_data[self.entry_offset..self.entry_offset + 32];
            let size_bytes = self.size.to_le_bytes();
            entry_slice[28..32].copy_from_slice(&size_bytes);
            self.write_cluster_chain(self.parent_cluster, &parent_data);
        }
        
        Ok(())
    }

    fn clone_inode(&self) -> Box<dyn Inode> {
        Box::new(Fat32Inode {
            disk: Arc::clone(&self.disk),
            parent_cluster: self.parent_cluster,
            entry_offset: self.entry_offset,
            first_cluster: self.first_cluster,
            name: self.name.clone(),
            is_dir: self.is_dir,
            size: self.size,
        })
    }
}

pub fn mount_fat32(vfs: &mut crate::fs::vfs::Vfs) -> KernelResult<()> {
    let volume = Fat32Volume::new();

    // Create a demo file in root directory on mount
    let root = volume.root_inode();
    let mut root_mut = root.clone_inode();
    if let Ok(mut file) = root_mut.create("hello.txt", FileType::Regular) {
        let _ = file.write(0, b"Hello from DeltaOS FAT32 Ramdisk!\n");
    }
    if let Ok(mut _dir) = root_mut.create("docs", FileType::Directory) {
        // Nested directory created successfully!
    }

    vfs.mount("/", Box::new(volume), crate::fs::vfs::MountFlags {
        read_only: false,
        no_exec: false,
        no_suid: false,
    })?;

    Ok(())
}
