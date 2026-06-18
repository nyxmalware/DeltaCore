#![no_std]
#![no_main]
#![feature(allocator_api)]
#![feature(alloc_error_handler)]
#![feature(abi_x86_interrupt)]
#![feature(const_mut_refs)]

extern crate alloc;

#[used]
#[link_section = ".note.Xen"]
static PVH_NOTE: [u32; 6] = [
    0x00000004,       // namesz = 4
    0x00000004,       // descsz = 4
    0x00000012,       // type = XEN_ELFNOTE_PHYS32_ENTRY (18)
    0x006E6558,       // name[0] = "Xen" (little-endian)
    0x00100000,       // desc = 32-bit entry point (0x100000)
    0x00000000,       // padding
];

use core::panic::PanicInfo;

mod memory;
mod sched;
mod fs;
mod module;
mod syscall;
mod interrupts;
mod arch;
mod drivers;

use memory::pmm::Pmm;
use memory::vmm::Vmm;
use memory::heap::KernelHeap;
use sched::scheduler::Scheduler;
use fs::vfs::Vfs;
use module::manager::ModuleManager;

extern "C" {
    fn solar_shell_start() -> !;
    fn solar_calc_start() -> !;
    fn solar_about_start() -> !;
    fn solar_gui_start() -> !;
}

const VGA_BUFFER: *mut u16 = 0x000B8000 as *mut u16;
const VGA_WIDTH: usize = 80;
const VGA_HEIGHT: usize = 25;

static mut KERNEL_STATE: KernelState = KernelState::new();

struct KernelState {
    pmm: Option<Pmm>,
    vmm: Option<Vmm>,
    scheduler: Option<Scheduler>,
    vfs: Option<Vfs>,
    module_manager: Option<ModuleManager>,
    vga_row: usize,
    vga_col: usize,
}

impl KernelState {
    const fn new() -> Self {
        KernelState {
            pmm: None,
            vmm: None,
            scheduler: None,
            vfs: None,
            module_manager: None,
            vga_row: 0,
            vga_col: 0,
        }
    }
}

fn vga_print(msg: &str) {
    unsafe {
        for byte in msg.bytes() {
            if byte == b'\n' {
                KERNEL_STATE.vga_row += 1;
                KERNEL_STATE.vga_col = 0;
            } else {
                let offset = KERNEL_STATE.vga_row * VGA_WIDTH + KERNEL_STATE.vga_col;
                core::ptr::write_volatile(VGA_BUFFER.add(offset), (byte as u16) | (0x0F << 8));
                KERNEL_STATE.vga_col += 1;
                if KERNEL_STATE.vga_col >= VGA_WIDTH {
                    KERNEL_STATE.vga_col = 0;
                    KERNEL_STATE.vga_row += 1;
                }
            }
            if KERNEL_STATE.vga_row >= VGA_HEIGHT {
                for row in 1..VGA_HEIGHT {
                    for col in 0..VGA_WIDTH {
                        let src = (row * VGA_WIDTH + col) as isize;
                        let dst = ((row - 1) * VGA_WIDTH + col) as isize;
                        let val = core::ptr::read_volatile(VGA_BUFFER.offset(src));
                        core::ptr::write_volatile(VGA_BUFFER.offset(dst), val);
                    }
                }
                for col in 0..VGA_WIDTH {
                    let offset = ((VGA_HEIGHT - 1) * VGA_WIDTH + col) as isize;
                    core::ptr::write_volatile(VGA_BUFFER.offset(offset), 0x0F20);
                }
                KERNEL_STATE.vga_row = VGA_HEIGHT - 1;
                KERNEL_STATE.vga_col = 0;
            }
        }
    }
}

pub fn vga_print_char(byte: u8) {
    let s = [byte];
    vga_print(unsafe { core::str::from_utf8_unchecked(&s) });
}

macro_rules! kprint {
    ($($arg:tt)*) => {{
        use core::fmt::Write;
        struct VgaWriter;
        impl Write for VgaWriter {
            fn write_str(&mut self, s: &str) -> core::fmt::Result {
                vga_print(s);
                Ok(())
            }
        }
        let _ = write!(VgaWriter, $($arg)*);
    }};
}

macro_rules! kprintln {
    () => (kprint!("\n"));
    ($($arg:tt)*) => {
        kprint!("{}\n", format_args!($($arg)*))
    };
}

#[no_mangle]
pub extern "C" fn kernel_main(magic: u64) -> ! {
    unsafe {
        for i in 0..(VGA_WIDTH * VGA_HEIGHT) {
            core::ptr::write_volatile(VGA_BUFFER.add(i), 0x0F20);
        }
    }
    KERNEL_STATE.vga_row = 0;
    KERNEL_STATE.vga_col = 0;

    kprintln!("======================================");
    kprintln!("  DeltaCore Kernel v0.1.0");
    kprintln!("  64-bit Rust Operating System");
    kprintln!("======================================");

    if magic != 0x2BADB002 {
        kprintln!("[PANIC] Invalid boot magic: {:#X}", magic);
        loop { unsafe { core::arch::asm!("hlt") }; }
    }
    kprintln!("[BOOT] Boot magic validated: {:#X}", magic);

    kprintln!("[INIT] Initializing Physical Memory Manager...");
    let pmm = unsafe { Pmm::new(0x100000, 64 * 1024 * 1024 * 1024) };
    unsafe { KERNEL_STATE.pmm = Some(pmm); }
    kprintln!("[INIT] PMM initialized");

    kprintln!("[INIT] Initializing Virtual Memory Manager...");
    let vmm = unsafe { Vmm::new() };
    unsafe { KERNEL_STATE.vmm = Some(vmm); }
    kprintln!("[INIT] VMM initialized");

    kprintln!("[INIT] Initializing kernel heap...");
    unsafe { KernelHeap::init(0x200000, 0x400000); }
    kprintln!("[INIT] Kernel heap initialized");

    kprintln!("[INIT] Setting up GDT and IDT...");
    unsafe {
        arch::gdt::init();
        arch::idt::init();
    }
    kprintln!("[INIT] GDT/IDT configured");

    kprintln!("[INIT] Initializing interrupt handlers...");
    interrupts::init();
    kprintln!("[INIT] Interrupt handlers registered");

    kprintln!("[INIT] Enabling interrupts...");
    unsafe { core::arch::asm!("sti") };
    kprintln!("[INIT] Interrupts enabled");

    kprintln!("[INIT] Initializing scheduler...");
    let scheduler = Scheduler::new();
    unsafe { KERNEL_STATE.scheduler = Some(scheduler); }
    kprintln!("[INIT] Scheduler initialized");

    kprintln!("[INIT] Initializing VFS...");
    let vfs = Vfs::new();
    unsafe { KERNEL_STATE.vfs = Some(vfs); }
    kprintln!("[INIT] VFS initialized");

    kprintln!("[INIT] Mounting NTFS partition...");
    {
        let vfs_ref = unsafe { KERNEL_STATE.vfs.as_mut().unwrap() };
        if let Err(e) = fs::ntfs::mount_ntfs(vfs_ref, 0) {
            kprintln!("[WARN] NTFS mount failed: {:?}", e);
        } else {
            kprintln!("[INIT] NTFS partition mounted at /");
        }
    }

    kprintln!("[INIT] Initializing module system...");
    let module_mgr = ModuleManager::new();
    unsafe { KERNEL_STATE.module_manager = Some(module_mgr); }
    kprintln!("[INIT] Module system ready");

    kprintln!("[INIT] Initializing C device drivers...");
    unsafe { drivers::init_c_drivers(); }
    kprintln!("[INIT] C drivers initialized");

    kprintln!("[INIT] Setting up system call interface...");
    syscall::init();
    kprintln!("[INIT] Syscall interface active");

    kprintln!("[INIT] Starting SolarOS user-space applications...");
    unsafe {
        if let Some(ref mut sched) = KERNEL_STATE.scheduler {
            sched.create_user_task(solar_shell_start as usize, "shell");
            sched.create_user_task(solar_calc_start as usize, "calc");
            sched.create_user_task(solar_about_start as usize, "about");
            sched.create_user_task(solar_gui_start as usize, "gui");
        }
    }

    kprintln!("======================================");
    kprintln!("  DeltaCore kernel initialized!");
    kprintln!("======================================");

    loop {
        unsafe {
            if let Some(ref mut sched) = KERNEL_STATE.scheduler {
                sched.tick();
            }
        }
        unsafe { core::arch::asm!("hlt") };
    }
}

#[panic_handler]
fn panic(info: &PanicInfo) -> ! {
    kprintln!();
    kprintln!("!!! KERNEL PANIC !!!");
    kprintln!("{}", info);
    loop {
        unsafe { core::arch::asm!("cli; hlt") };
    }
}

#[alloc_error_handler]
fn alloc_error(layout: core::alloc::Layout) -> ! {
    panic!("Memory allocation error: size={}, align={}", layout.size(), layout.align());
}
