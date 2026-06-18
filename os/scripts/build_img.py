import os
import sys
import struct
import subprocess

def lfn_checksum(short_name: bytes) -> int:
    chk = 0
    for b in short_name:
        chk = (((chk & 1) << 7) | (chk >> 1)) + b
        chk &= 0xFF
    return chk

def generate_short_name(long_name: str, index: int) -> bytes:
    parts = long_name.rsplit(".", 1)
    base = parts[0].upper().replace(".", "").replace(" ", "")
    ext = parts[1].upper() if len(parts) > 1 else ""
    ext = ext[:3]
    
    if len(base) <= 8 and (len(parts[1]) <= 3 if len(parts) > 1 else True):
        return base.ljust(8)[:8].encode("ascii") + ext.ljust(3)[:3].encode("ascii")
    else:
        suffix = f"~{index}"
        base = base[:8 - len(suffix)] + suffix
        return base.encode("ascii") + ext.ljust(3)[:3].encode("ascii")

def create_lfn_entries(long_name: str, short_name: bytes) -> list:
    checksum = lfn_checksum(short_name)
    name_chars = [ord(c) for c in long_name] + [0x0000]
    while len(name_chars) % 13 != 0:
        name_chars.append(0xFFFF)
    
    entries = []
    num_entries = len(name_chars) // 13
    
    for i in range(num_entries):
        seq = (i + 1)
        if i == num_entries - 1:
            seq |= 0x40
            
        chunk = name_chars[i*13 : (i+1)*13]
        
        lfn = bytearray(32)
        lfn[0] = seq
        lfn[1:11] = struct.pack("<5H", *chunk[0:5])
        lfn[11] = 0x0F # Attr LFN
        lfn[12] = 0x00
        lfn[13] = checksum
        lfn[14:26] = struct.pack("<6H", *chunk[5:11])
        lfn[28:32] = struct.pack("<2H", *chunk[11:13])
        
        entries.append(lfn)
        
    entries.reverse()
    return entries

def make_hdd_image():
    # Paths
    root_dir = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
    core_build_dir = os.path.join(root_dir, "core", "build")
    kernel_elf = os.path.join(core_build_dir, "deltacore.elf")
    limine_cfg = os.path.join(root_dir, "core", "limine.conf")
    limine_sys = os.path.join(root_dir, "os", "limine-binary", "limine-bios.sys")
    limine_exe = os.path.join(root_dir, "os", "limine-binary", "limine-tool-windows-x86", "limine.exe")
    out_img = os.path.join(root_dir, "os", "build", "solaros64.img")

    # Ensure output directory exists
    os.makedirs(os.path.dirname(out_img), exist_ok=True)

    print(f"Kernel ELF: {kernel_elf}")
    print(f"Limine Config: {limine_cfg}")
    print(f"Limine Sys: {limine_sys}")
    print(f"Output Image: {out_img}")

    if not os.path.exists(kernel_elf):
        print("Error: Kernel ELF not found. Run build.ps1 first.")
        sys.exit(1)
    if not os.path.exists(limine_cfg):
        print("Error: limine.conf not found.")
        sys.exit(1)
    if not os.path.exists(limine_sys):
        print("Error: limine-bios.sys not found.")
        sys.exit(1)

    # Read files
    with open(kernel_elf, "rb") as f:
        kernel_data = f.read()
    with open(limine_cfg, "rb") as f:
        cfg_data = f.read()
    with open(limine_sys, "rb") as f:
        sys_data = f.read()

    # Geometry & Layout
    # Disk size: 20MB = 40960 sectors
    sector_size = 512
    part_start_sector = 2048
    part_size_sectors = 38912
    total_sectors = part_start_sector + part_size_sectors

    # FAT16 parameters
    sectors_per_cluster = 4
    cluster_size = sectors_per_cluster * sector_size # 2048 bytes
    reserved_sectors = 8
    num_fats = 2
    root_dir_entries = 512
    root_dir_sectors = (root_dir_entries * 32 + sector_size - 1) // sector_size # 32 sectors
    media_descriptor = 0xF8
    sectors_per_fat = 38

    data_start_sector = reserved_sectors + (num_fats * sectors_per_fat) + root_dir_sectors

    # Create empty disk buffer
    disk_buf = bytearray(total_sectors * sector_size)

    # 1. Master Boot Record (MBR) at sector 0
    # Partition 1 entry
    part_entry = struct.pack(
        "<B3sB3sII",
        0x80, # Active
        b"\x01\x01\x00", # CHS start
        0x06, # FAT16
        b"\xfe\xff\xff", # CHS end
        part_start_sector,
        part_size_sectors
    )
    disk_buf[446:446+16] = part_entry
    disk_buf[510:512] = b"\x55\xAA"

    # 2. Partition 1 Boot Sector (BPB) at part_start_sector
    bpb_offset = part_start_sector * sector_size
    bpb = bytearray(sector_size)
    bpb[0:3] = b"\xEB\x3C\x90"
    bpb[3:11] = b"MSDOS5.0"
    struct.pack_into("<H", bpb, 11, sector_size)
    bpb[13] = sectors_per_cluster
    struct.pack_into("<H", bpb, 14, reserved_sectors)
    bpb[16] = num_fats
    struct.pack_into("<H", bpb, 17, root_dir_entries)
    struct.pack_into("<H", bpb, 19, part_size_sectors if part_size_sectors < 65536 else 0)
    bpb[21] = media_descriptor
    struct.pack_into("<H", bpb, 22, sectors_per_fat)
    struct.pack_into("<H", bpb, 24, 63) # Sectors per track
    struct.pack_into("<H", bpb, 26, 16) # Heads
    struct.pack_into("<I", bpb, 28, part_start_sector) # Hidden sectors
    struct.pack_into("<I", bpb, 32, 0 if part_size_sectors < 65536 else part_size_sectors) # Large sectors
    bpb[36] = 0x80
    bpb[37] = 0x00
    bpb[38] = 0x29
    struct.pack_into("<I", bpb, 39, 0x12345678)
    bpb[43:54] = b"SOLAROSBOOT"
    bpb[54:62] = b"FAT16   "
    bpb[510:512] = b"\x55\xAA"

    disk_buf[bpb_offset:bpb_offset+sector_size] = bpb

    # Initialize FAT tables
    fat1_offset = (part_start_sector + reserved_sectors) * sector_size
    fat2_offset = (part_start_sector + reserved_sectors + sectors_per_fat) * sector_size

    struct.pack_into("<H", disk_buf, fat1_offset, 0xFFF0 | media_descriptor)
    struct.pack_into("<H", disk_buf, fat1_offset + 2, 0xFFFF)
    struct.pack_into("<H", disk_buf, fat2_offset, 0xFFF0 | media_descriptor)
    struct.pack_into("<H", disk_buf, fat2_offset + 2, 0xFFFF)

    root_dir_offset = (part_start_sector + reserved_sectors + num_fats * sectors_per_fat) * sector_size
    data_area_offset = (part_start_sector + data_start_sector) * sector_size

    # Files to write
    files = [
        ("deltacore.elf", kernel_data),
        ("limine.conf", cfg_data),
        ("limine-bios.sys", sys_data)
    ]

    current_cluster = 2
    root_entry_idx = 0

    for filename, content in files:
        short_name = generate_short_name(filename, 1)
        
        # Write LFN entries
        lfn_entries = create_lfn_entries(filename, short_name)
        for lfn in lfn_entries:
            entry_offset = root_dir_offset + root_entry_idx * 32
            disk_buf[entry_offset : entry_offset + 32] = lfn
            root_entry_idx += 1
            
        # Write standard directory entry
        size = len(content)
        num_clusters = (size + cluster_size - 1) // cluster_size

        print(f"Writing {filename} (short name: {short_name.decode('ascii')}, {size} bytes, {num_clusters} clusters) starting at cluster {current_cluster}")

        entry_offset = root_dir_offset + root_entry_idx * 32
        disk_buf[entry_offset : entry_offset + 11] = short_name
        disk_buf[entry_offset + 11] = 0x00 # Archive
        struct.pack_into("<H", disk_buf, entry_offset + 26, current_cluster)
        struct.pack_into("<I", disk_buf, entry_offset + 28, size)

        root_entry_idx += 1

        # Write data to data area and populate FAT
        for i in range(num_clusters):
            chunk_start = i * cluster_size
            chunk_end = min(chunk_start + cluster_size, size)
            chunk = content[chunk_start:chunk_end]

            clust_offset = data_area_offset + (current_cluster + i - 2) * cluster_size
            disk_buf[clust_offset : clust_offset + len(chunk)] = chunk

            fat_entry_offset = (current_cluster + i) * 2
            next_val = 0xFFFF if i == num_clusters - 1 else current_cluster + i + 1

            struct.pack_into("<H", disk_buf, fat1_offset + fat_entry_offset, next_val)
            struct.pack_into("<H", disk_buf, fat2_offset + fat_entry_offset, next_val)

        current_cluster += num_clusters

    # Write disk buffer to file
    with open(out_img, "wb") as f:
        f.write(disk_buf)

    print("Successfully built raw FAT16 MBR disk image.")

    # Apply limine bios-install
    if os.path.exists(limine_exe):
        print(f"Installing Limine BIOS bootloader on {out_img}...")
        try:
            res = subprocess.run([limine_exe, "bios-install", out_img], capture_output=True, text=True, check=True)
            print(res.stdout)
            print("Limine bootloader installed successfully!")
        except Exception as e:
            print(f"Error running limine bios-install: {e}")
            if hasattr(e, "stderr") and e.stderr:
                print(e.stderr)
    else:
        print(f"Warning: limine.exe not found at {limine_exe}. Bootloader not installed.")

if __name__ == "__main__":
    make_hdd_image()
