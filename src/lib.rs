#![no_std]
#![feature(allocator_api)]
#![feature(alloc_error_handler)]
#![feature(abi_x86_interrupt)]
// const_mut_refs is stable since Rust 1.83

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

pub mod memory;
pub mod sched;
pub mod fs;
pub mod module;
pub mod syscall;
pub mod interrupts;
pub mod arch;
pub mod drivers;
pub mod calc;

pub use memory::pmm::Pmm;
pub use memory::vmm::Vmm;
pub use memory::heap::SlabAllocator as KernelHeap;
pub use sched::scheduler::Scheduler;
pub use sched::task::Task;
pub use fs::vfs::Vfs;
pub use module::manager::ModuleManager;

pub const PAGE_SIZE: usize = 4096;
pub const PAGE_SIZE_2MB: usize = 2 * 1024 * 1024;
pub const PAGE_SIZE_1GB: usize = 1024 * 1024 * 1024;
pub const KERNEL_BASE: usize = 0x100000;
pub const HEAP_BASE: usize = 0x200000;
pub const HEAP_SIZE: usize = 0x400000;
pub const USER_SPACE_START: usize = 0x1_0000_0000;
pub const VGA_BUFFER: usize = 0x000B8000;
pub const PAGE_ENTRIES: usize = 512;

pub type PhysAddr = usize;
pub type VirtAddr = usize;
pub type PageFrame = usize;
pub type KernelResult<T> = Result<T, KernelError>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KernelError {
    OutOfMemory,
    InvalidAddress,
    PageNotMapped,
    PageAlreadyMapped,
    InvalidArgument,
    DeviceNotFound,
    FileSystemNotFound,
    FileNotFound,
    IoError,
    ModuleNotFound,
    AccessDenied,
    GeneralFault,
}

impl From<KernelError> for isize {
    fn from(e: KernelError) -> isize {
        match e {
            KernelError::OutOfMemory => -12,
            KernelError::InvalidAddress => -14,
            KernelError::PageNotMapped => -2,
            KernelError::PageAlreadyMapped => -17,
            KernelError::InvalidArgument => -22,
            KernelError::DeviceNotFound => -19,
            KernelError::FileSystemNotFound => -19,
            KernelError::FileNotFound => -2,
            KernelError::IoError => -5,
            KernelError::ModuleNotFound => -2,
            KernelError::AccessDenied => -13,
            KernelError::GeneralFault => -1,
        }
    }
}

#[inline(always)]
pub fn inb(port: u16) -> u8 {
    unsafe {
        let value: u8;
        core::arch::asm!(
            "in al, dx",
            out("al") value,
            in("dx") port,
            options(nomem, nostack)
        );
        value
    }
}

#[inline(always)]
pub fn outb(port: u16, value: u8) {
    unsafe {
        core::arch::asm!(
            "out dx, al",
            in("dx") port,
            in("al") value,
            options(nomem, nostack)
        );
    }
}

#[inline(always)]
pub fn inl(port: u16) -> u32 {
    unsafe {
        let value: u32;
        core::arch::asm!(
            "in eax, dx",
            out("eax") value,
            in("dx") port,
            options(nomem, nostack)
        );
        value
    }
}

#[inline(always)]
pub fn outl(port: u16, value: u32) {
    unsafe {
        core::arch::asm!(
            "out dx, eax",
            in("dx") port,
            in("eax") value,
            options(nomem, nostack)
        );
    }
}

#[inline(always)]
pub fn cli() {
    unsafe { core::arch::asm!("cli", options(nomem, nostack)) }
}

#[inline(always)]
pub fn invlpg(addr: usize) {
    unsafe {
        core::arch::asm!("invlpg [{}]", in(reg) addr, options(nomem, nostack));
    }
}

use core::panic::PanicInfo;

const VGA_BUF: *mut u16 = 0x000B8000 as *mut u16;
const VGA_W: usize = 80;
const VGA_H: usize = 25;

static mut KERNEL_STATE: KernelState = KernelState::new();
static mut DEV_MODE: bool = false;

struct KernelState {
    pmm: Option<Pmm>,
    vmm: Option<Vmm>,
    scheduler: Option<Scheduler>,
    vfs: Option<Vfs>,
    module_manager: Option<ModuleManager>,
    vga_row: usize,
    vga_col: usize,
    vga_color: u8,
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
            vga_color: 0x0F,
        }
    }
}

pub fn serial_putchar(byte: u8) {
    // Wait until transmit holding register is empty (LSR bit 5)
    while (inb(0x3FD) & 0x20) == 0 {}
    outb(0x3F8, byte);
}

pub fn serial_has_data() -> bool {
    (inb(0x3FD) & 0x01) != 0
}

pub fn serial_read_char() -> u8 {
    inb(0x3F8)
}

pub fn serial_print(msg: &str) {
    for byte in msg.bytes() {
        if byte == b'\n' {
            serial_putchar(b'\r');
        }
        serial_putchar(byte);
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum AnsiState {
    Normal,
    Esc,
    Brace,
    Param,
}

static mut ANSI_STATE: AnsiState = AnsiState::Normal;
static mut ANSI_PARAMS: [u32; 8] = [0; 8];
static mut ANSI_PARAM_IDX: usize = 0;
static mut ANSI_IN_PARAM: bool = false;
static mut ANSI_BOLD: bool = false;

fn unicode_to_cp437(c: char) -> u8 {
    match c {
        // Single line box drawing
        '─' => 0xC4,
        '│' => 0xB3,
        '┌' => 0xDA,
        '┐' => 0xBF,
        '└' => 0xC0,
        '┘' => 0xD9,
        '├' => 0xC3,
        '┤' => 0xB4,
        '┬' => 0xC2,
        '┴' => 0xC1,
        '┼' => 0xC5,
        // Double line box drawing
        '═' => 0xCD,
        '║' => 0xBA,
        '╔' => 0xC9,
        '╗' => 0xBB,
        '╚' => 0xC8,
        '╝' => 0xBC,
        '╠' => 0xCC,
        '╣' => 0xB9,
        '╦' => 0xCB,
        '╩' => 0xCA,
        '╬' => 0xCE,
        // Block elements
        '░' => 0xB0,
        '▒' => 0xB1,
        '▓' => 0xB2,
        '█' => 0xDB,
        _ => {
            let val = c as u32;
            if val < 128 {
                val as u8
            } else {
                b'?'
            }
        }
    }
}

fn ansi_to_vga(ansi: u8) -> u8 {
    match ansi {
        0 => 0, // Black
        1 => 4, // Red
        2 => 2, // Green
        3 => 6, // Yellow / Brown
        4 => 1, // Blue
        5 => 5, // Magenta
        6 => 3, // Cyan
        7 => 7, // White
        _ => 7,
    }
}

fn vga_check_scroll() {
    unsafe {
        if KERNEL_STATE.vga_row >= VGA_H {
            for row in 1..VGA_H {
                for col in 0..VGA_W {
                    let src = (row * VGA_W + col) as isize;
                    let dst = ((row - 1) * VGA_W + col) as isize;
                    let val = core::ptr::read_volatile(VGA_BUF.offset(src));
                    core::ptr::write_volatile(VGA_BUF.offset(dst), val);
                }
            }
            for col in 0..VGA_W {
                let offset = ((VGA_H - 1) * VGA_W + col) as isize;
                core::ptr::write_volatile(VGA_BUF.offset(offset), 0x0F20);
            }
            KERNEL_STATE.vga_row = VGA_H - 1;
            KERNEL_STATE.vga_col = 0;
        }
    }
}

fn execute_ansi_command(cmd: u8, params: [u32; 8], len: usize) {
    unsafe {
        match cmd {
            b'H' | b'f' => {
                let row = if len > 0 && params[0] > 0 {
                    (params[0] - 1) as usize
                } else {
                    0
                };
                let col = if len > 1 && params[1] > 0 {
                    (params[1] - 1) as usize
                } else {
                    0
                };
                KERNEL_STATE.vga_row = if row < VGA_H { row } else { VGA_H - 1 };
                KERNEL_STATE.vga_col = if col < VGA_W { col } else { VGA_W - 1 };
            }
            b'm' => {
                if len == 0 {
                    KERNEL_STATE.vga_color = 0x0F;
                    ANSI_BOLD = false;
                } else {
                    let mut fg = (KERNEL_STATE.vga_color & 0x0F) as u8;
                    let mut bg = ((KERNEL_STATE.vga_color >> 4) & 0x0F) as u8;
                    if ANSI_BOLD && fg >= 8 { fg -= 8; }
                    
                    for i in 0..len {
                        let p = params[i];
                        match p {
                            0 => {
                                fg = 7;
                                bg = 0;
                                ANSI_BOLD = false;
                            }
                            1 => {
                                ANSI_BOLD = true;
                            }
                            30..=37 => {
                                fg = ansi_to_vga((p - 30) as u8);
                            }
                            39 => {
                                fg = 7;
                            }
                            40..=47 => {
                                bg = ansi_to_vga((p - 40) as u8);
                            }
                            49 => {
                                bg = 0;
                            }
                            _ => {}
                        }
                    }
                    KERNEL_STATE.vga_color = (bg << 4) | (fg + if ANSI_BOLD { 8 } else { 0 });
                }
            }
            b'J' => {
                if len > 0 && params[0] == 2 {
                    vga_clear();
                    KERNEL_STATE.vga_row = 0;
                    KERNEL_STATE.vga_col = 0;
                }
            }
            _ => {}
        }
    }
}

fn vga_write_byte(byte: u8) {
    unsafe {
        match ANSI_STATE {
            AnsiState::Normal => {
                if byte == 0x1B {
                    ANSI_STATE = AnsiState::Esc;
                } else if byte == b'\n' {
                    KERNEL_STATE.vga_row += 1;
                    KERNEL_STATE.vga_col = 0;
                    vga_check_scroll();
                } else if byte == b'\r' {
                    KERNEL_STATE.vga_col = 0;
                } else if byte == 8 {
                    if KERNEL_STATE.vga_col > 0 {
                        KERNEL_STATE.vga_col -= 1;
                        let offset = KERNEL_STATE.vga_row * VGA_W + KERNEL_STATE.vga_col;
                        core::ptr::write_volatile(VGA_BUF.add(offset), 0x0F20);
                    }
                } else {
                    let offset = KERNEL_STATE.vga_row * VGA_W + KERNEL_STATE.vga_col;
                    core::ptr::write_volatile(
                        VGA_BUF.add(offset),
                        (byte as u16) | ((KERNEL_STATE.vga_color as u16) << 8),
                    );
                    KERNEL_STATE.vga_col += 1;
                    if KERNEL_STATE.vga_col >= VGA_W {
                        KERNEL_STATE.vga_col = 0;
                        KERNEL_STATE.vga_row += 1;
                        vga_check_scroll();
                    }
                }
            }
            AnsiState::Esc => {
                if byte == b'[' {
                    ANSI_PARAMS = [0; 8];
                    ANSI_PARAM_IDX = 0;
                    ANSI_IN_PARAM = false;
                    ANSI_STATE = AnsiState::Brace;
                } else {
                    ANSI_STATE = AnsiState::Normal;
                }
            }
            AnsiState::Brace | AnsiState::Param => {
                if byte >= b'0' && byte <= b'9' {
                    ANSI_PARAMS[ANSI_PARAM_IDX] = ANSI_PARAMS[ANSI_PARAM_IDX] * 10 + (byte - b'0') as u32;
                    ANSI_IN_PARAM = true;
                    ANSI_STATE = AnsiState::Param;
                } else if byte == b';' {
                    if ANSI_IN_PARAM {
                        ANSI_PARAM_IDX += 1;
                        if ANSI_PARAM_IDX >= 8 { ANSI_PARAM_IDX = 7; }
                        ANSI_IN_PARAM = false;
                    } else {
                        ANSI_PARAMS[ANSI_PARAM_IDX] = 0;
                        ANSI_PARAM_IDX += 1;
                        if ANSI_PARAM_IDX >= 8 { ANSI_PARAM_IDX = 7; }
                    }
                    ANSI_STATE = AnsiState::Param;
                } else {
                    if ANSI_IN_PARAM {
                        ANSI_PARAM_IDX += 1;
                    }
                    execute_ansi_command(byte, ANSI_PARAMS, ANSI_PARAM_IDX);
                    ANSI_STATE = AnsiState::Normal;
                }
            }
        }
    }
}

pub fn vga_print(msg: &str) {
    serial_print(msg);
    for c in msg.chars() {
        let cp_byte = unicode_to_cp437(c);
        vga_write_byte(cp_byte);
    }
}

pub fn vga_print_char(byte: u8) {
    serial_putchar(byte);
    vga_write_byte(byte);
}

pub fn vga_set_color(fg: u8, bg: u8) {
    unsafe {
        KERNEL_STATE.vga_color = (bg << 4) | fg;
    }
}

pub fn vga_clear() {
    unsafe {
        for i in 0..(VGA_W * VGA_H) {
            core::ptr::write_volatile(VGA_BUF.add(i), 0x0F20);
        }
        KERNEL_STATE.vga_row = 0;
        KERNEL_STATE.vga_col = 0;
    }
}

#[macro_export]
macro_rules! kprint {
    ($($arg:tt)*) => {{
        struct VgaWriter;
        impl core::fmt::Write for VgaWriter {
            fn write_str(&mut self, s: &str) -> core::fmt::Result {
                $crate::vga_print(s);
                Ok(())
            }
        }
        let _ = core::fmt::Write::write_fmt(&mut VgaWriter, format_args!($($arg)*));
    }};
}

#[macro_export]
macro_rules! kprintln {
    () => ($crate::kprint!("\n"));
    ($($arg:tt)*) => {
        $crate::kprint!("{}\n", format_args!($($arg)*))
    };
}

fn read_rtc() -> (u8, u8, u8, u8, u8, u8) {
    fn read_cmos(reg: u8) -> u8 {
        crate::outb(0x70, reg);
        crate::inb(0x71)
    }
    fn bcd_to_binary(val: u8) -> u8 {
        (val & 0x0F) + ((val >> 4) * 10)
    }

    let seconds = bcd_to_binary(read_cmos(0x00));
    let minutes = bcd_to_binary(read_cmos(0x02));
    let hours = bcd_to_binary(read_cmos(0x04));
    let day = bcd_to_binary(read_cmos(0x07));
    let month = bcd_to_binary(read_cmos(0x08));
    let year = bcd_to_binary(read_cmos(0x09));
    (seconds, minutes, hours, day, month, year)
}

fn cmd_info() {
    kprintln!("========================================");
    kprintln!("  DeltaCore v0.1.0");
    kprintln!("  64-bit Rust Operating System");
    kprintln!("========================================");
    kprintln!("  Architecture:   x86_64 (long mode)");
    kprintln!("  Kernel:         Rust #![no_std]");
    kprintln!("  Bootloader:     NASM (multiboot2)");
    kprintln!("  Memory Manager: PMM (bitmap) + VMM (4-level paging)");
    kprintln!("  Heap:           Slab allocator (10 classes)");
    kprintln!("  Scheduler:      Round-Robin + priorities");
    kprintln!("  VFS:            Trait-oriented (FAT32 + ramfs)");
    kprintln!("  Drivers:        AHCI, NVMe, PS/2 Keyboard (C)");
    kprintln!("  Shell:          Kernel-space CLI");
    unsafe {
        if let Some(ref pmm) = KERNEL_STATE.pmm {
            kprintln!("  PMM free:       {} pages ({} KB)", pmm.available_pages(), pmm.free_memory() / 1024);
            kprintln!("  PMM total:      {} pages ({} MB)", pmm.total_pages(), pmm.total_pages() * 4096 / 1024 / 1024);
        }
        kprintln!("  Dev mode:       {}", if DEV_MODE { "ON" } else { "OFF" });
    }
    kprintln!("========================================");
}

fn cmd_time() {
    let (sec, min, hour, day, month, year) = read_rtc();
    kprintln!("RTC: 20{:02}-{:02}-{:02} {:02}:{:02}:{:02}", year, month, day, hour, min, sec);
}

fn cmd_dev() {
    unsafe {
        DEV_MODE = !DEV_MODE;
        if DEV_MODE {
            vga_set_color(0x0A, 0x00);
            kprintln!("[DEV] Developer mode ON");
            kprintln!("[DEV] Access: root");
            kprintln!("[DEV] Features: memory dump, register view, direct I/O");

            if let Some(ref pmm) = KERNEL_STATE.pmm {
                kprintln!("[DEV] PMM: {} free / {} total pages", pmm.available_pages(), pmm.total_pages());
                kprintln!("[DEV] PMM bitmap at: {:#X}", 0x500000);
            }
            if let Some(ref _vmm) = KERNEL_STATE.vmm {
                kprintln!("[DEV] VMM: PML4 at CR3");
            }
            kprintln!("[DEV] Heap: {:#X}-{:#X}", 0x200000, 0x400000);
            let kend = get_kernel_end();
            kprintln!("[DEV] Kernel end: {:#X}", kend);
        } else {
            vga_set_color(0x0F, 0x00);
            kprintln!("[DEV] Developer mode OFF");
        }
    }
}

fn cmd_dev_mem(args: &[&str]) {
    if args.len() < 2 {
        kprintln!("Usage: mem <address>");
        return;
    }
    let addr = parse_hex(args[1]);
    if addr == 0 {
        kprintln!("Invalid address");
        return;
    }
    unsafe {
        let ptr = addr as *const u8;
        kprintln!("Memory at {:#X}:", addr);
        for i in 0..64 {
            if i % 16 == 0 {
                kprint!("\n  {:#X}: ", addr + i);
            }
            let val = core::ptr::read_volatile(ptr.add(i));
            kprint!("{:02X} ", val);
        }
        kprintln!();
    }
}

fn cmd_dev_regs() {
    unsafe {
        let cr0: u64;
        let cr2: u64;
        let cr3: u64;
        let cr4: u64;
        core::arch::asm!("mov {}, cr0", out(reg) cr0, options(nomem, nostack));
        core::arch::asm!("mov {}, cr2", out(reg) cr2, options(nomem, nostack));
        core::arch::asm!("mov {}, cr3", out(reg) cr3, options(nomem, nostack));
        core::arch::asm!("mov {}, cr4", out(reg) cr4, options(nomem, nostack));
        kprintln!("CR0: {:#X}", cr0);
        kprintln!("CR2: {:#X}", cr2);
        kprintln!("CR3: {:#X}", cr3);
        kprintln!("CR4: {:#X}", cr4);
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Lang {
    En,
    Ru,
}

struct Messages {
    title: &'static str,
    subtitle: &'static str,
    expr_title: &'static str,
    result_title: &'static str,
    error_title: &'static str,
    history_title: &'static str,
    help_title: &'static str,
    placeholder: &'static str,
    waiting: &'static str,
    no_history: &'static str,
    help_bar: &'static str,
}

impl Messages {
    fn new(lang: Lang) -> Self {
        match lang {
            Lang::En => Messages {
                title: " TUI Calculator ",
                subtitle: " by Halifolium Studio ",
                expr_title: " Expression ",
                result_title: " Result ",
                error_title: " Error ",
                history_title: " History ",
                help_title: " Help ",
                placeholder: "Type expression here...",
                waiting: "Waiting for input...",
                no_history: " No history yet",
                help_bar: "Tab: Lang | ?: Help | Esc: Clear/Quit | Enter: Calc | Up/Down: Hist",
            },
            Lang::Ru => Messages {
                title: " TUI Калькулятор ",
                subtitle: " от Halifolium Studio ",
                expr_title: " Выражение ",
                result_title: " Результат ",
                error_title: " Ошибка ",
                history_title: " История ",
                help_title: " Помощь ",
                placeholder: "Введите выражение...",
                waiting: "Ожидание ввода...",
                no_history: " История пуста",
                help_bar: "Tab: Язык | ?: Помощь | Esc: Очистить/Выход | Enter: Считать | Up/Down: Ист",
            }
        }
    }
}

fn add_decimal_separators(s: &str) -> alloc::string::String {
    use alloc::string::String;
    use alloc::vec::Vec;
    
    if let Some(dot_pos) = s.find('.') {
        let int_part = &s[..dot_pos];
        let frac_part = &s[dot_pos..];
        let neg = int_part.starts_with('-');
        let digits = if neg { &int_part[1..] } else { int_part };
        let mut result = String::new();
        if neg {
            result.push('-');
        }
        let chars: Vec<char> = digits.chars().collect();
        for (i, ch) in chars.iter().enumerate() {
            if i > 0 && (chars.len() - i) % 3 == 0 {
                result.push(' ');
            }
            result.push(*ch);
        }
        result.push_str(frac_part);
        result
    } else {
        let neg = s.starts_with('-');
        let digits = if neg { &s[1..] } else { s };
        let mut result = String::new();
        if neg {
            result.push('-');
        }
        let chars: Vec<char> = digits.chars().collect();
        for (i, ch) in chars.iter().enumerate() {
            if i > 0 && (chars.len() - i) % 3 == 0 {
                result.push(' ');
            }
            result.push(*ch);
        }
        result
    }
}

fn format_number(n: f64) -> alloc::string::String {
    let abs_n = if n < 0.0 { -n } else { n };
    let fract = n - (n as i64 as f64);
    if fract == 0.0 && abs_n < 1e15 {
        alloc::format!("{}", n as i64)
    } else {
        let mut s = alloc::format!("{:.10}", n);
        while s.ends_with('0') {
            s.pop();
        }
        if s.ends_with('.') {
            s.pop();
        }
        add_decimal_separators(&s)
    }
}

fn draw_help_modal(lang: Lang) {
    tui_draw_double_box(2, 10, 60, 19, if matches!(lang, Lang::En) { " Help & Documentation " } else { " Справка и Документация " });
    
    let is_en = matches!(lang, Lang::En);
    
    tui_set_cursor(4, 12);
    tui_set_color(3, 0, true); // Yellow
    kprint!("{}", if is_en { "Operators:" } else { "Операторы:" });
    tui_reset_color();
    
    tui_set_cursor(5, 14);
    kprint!("{}", if is_en { "+ - * / % ^  : Basic Math" } else { "+ - * / % ^  : Базовая математика" });
    tui_set_cursor(6, 14);
    kprint!("{}", if is_en { "sqrt(x)      : Square Root" } else { "sqrt(x)      : Квадратный корень" });
    tui_set_cursor(7, 14);
    kprint!("{}", if is_en { "pi, e        : Constants" } else { "pi, e        : Константы" });
    
    tui_set_cursor(9, 12);
    tui_set_color(3, 0, true); // Yellow
    kprint!("{}", if is_en { "Features:" } else { "Возможности:" });
    tui_reset_color();
    
    tui_set_cursor(10, 14);
    kprint!("{}", if is_en { "Implicit multiplication: 2(3+4) = 14" } else { "Неявное умножение: 2(3+4) = 14" });
    tui_set_cursor(11, 14);
    kprint!("{}", if is_en { "Live preview of results while typing" } else { "Предпросмотр результата на лету" });
    tui_set_cursor(12, 14);
    kprint!("{}", if is_en { "Up/Down arrows to load history" } else { "Стрелки Вверх/Вниз для истории" });
    
    tui_set_cursor(14, 12);
    tui_set_color(3, 0, true); // Yellow
    kprint!("{}", if is_en { "Keybindings:" } else { "Горячие клавиши:" });
    tui_reset_color();
    
    tui_set_cursor(15, 14);
    kprint!("{}", if is_en { "Tab      : Toggle EN/RU language" } else { "Tab      : Сменить язык EN/RU" });
    tui_set_cursor(16, 14);
    kprint!("{}", if is_en { "?        : Toggle this Help screen" } else { "?        : Открыть/закрыть справку" });
    tui_set_cursor(17, 14);
    kprint!("{}", if is_en { "Esc      : Clear input / Exit" } else { "Esc      : Очистить ввод / Выход" });
    tui_set_cursor(18, 14);
    kprint!("{}", if is_en { "Enter    : Calculate expression" } else { "Enter    : Считать выражение" });
    
    tui_set_cursor(20, 12);
    tui_set_color(2, 0, true); // Green
    kprint!("{}", if is_en { "Press any key to close help..." } else { "Нажмите любую клавишу для закрытия..." });
    tui_reset_color();
}

fn run_calc_tui() {
    use alloc::string::String;
    use alloc::string::ToString;
    use alloc::vec::Vec;
    
    let original_color = unsafe { KERNEL_STATE.vga_color };
    
    let mut input = String::new();
    let mut cursor = 0;
    let mut result = String::new();
    let mut error: Option<String> = None;
    let mut error_position: Option<usize> = None;
    let mut history: Vec<(String, String)> = Vec::new();
    let mut history_browse: Option<usize> = None;
    let mut history_draft = String::new();
    let mut lang = Lang::En;
    let mut show_help = false;
    
    let mut needs_redraw = true;
    
    loop {
        if needs_redraw {
            vga_clear();
            if show_help {
                draw_help_modal(lang);
            } else {
                let m = Messages::new(lang);
                
                // Outer Box
                tui_draw_double_box(0, 0, 80, 24, m.title);
                
                // Subtitle / Banner
                tui_set_cursor(1, 24);
                tui_set_color(8, 0, false); // Gray
                kprint!("{}", m.subtitle);
                tui_reset_color();
                
                // Expression Box
                tui_draw_box(3, 2, 76, 3, m.expr_title);
                
                // Draw input text
                tui_set_cursor(4, 3);
                if input.is_empty() {
                    tui_set_color(8, 0, false); // Gray placeholder
                    kprint!("{}", m.placeholder);
                    tui_reset_color();
                } else {
                    let display_width = 72;
                    let start_idx = if cursor >= display_width {
                        cursor - display_width + 1
                    } else {
                        0
                    };
                    let end_idx = (start_idx + display_width).min(input.len());
                    kprint!("{}", &input[start_idx..end_idx]);
                }
                
                // Result Box
                let has_error = error.is_some();
                tui_draw_box(6, 2, 76, 3, if has_error { m.error_title } else { m.result_title });
                tui_set_cursor(7, 4);
                if let Some(ref err_msg) = error {
                    tui_set_color(4, 0, true); // Red for error
                    kprint!("{}", err_msg);
                    tui_reset_color();
                } else if !result.is_empty() {
                    tui_set_color(2, 0, true); // Green for result
                    kprint!("= {}", result);
                    tui_reset_color();
                } else {
                    // Live preview while typing
                    let preview = if input.trim().is_empty() {
                        None
                    } else {
                        match calc::evaluate(&input) {
                            Ok(val) => Some(format_number(val)),
                            Err(_) => None,
                        }
                    };
                    if let Some(ref prev_val) = preview {
                        tui_set_color(8, 0, false); // Gray preview
                        kprint!("= {}", prev_val);
                        tui_reset_color();
                    } else {
                        tui_set_color(8, 0, false); // Gray waiting
                        kprint!("{}", m.waiting);
                        tui_reset_color();
                    }
                }
                
                // History Box
                tui_draw_box(9, 2, 76, 13, m.history_title);
                if history.is_empty() {
                    tui_set_cursor(15, 32);
                    tui_set_color(8, 0, false); // Gray
                    kprint!("{}", m.no_history);
                    tui_reset_color();
                } else {
                    let start_y = 10;
                    let max_lines = 11;
                    let history_len = history.len();
                    let print_count = history_len.min(max_lines);
                    for i in 0..print_count {
                        let hist_idx = history_len - print_count + i;
                        let (h_expr, h_res) = &history[hist_idx];
                        
                        tui_set_cursor(start_y + i, 4);
                        let is_selected = Some(history_len - 1 - hist_idx) == history_browse;
                        if is_selected {
                            tui_set_color(3, 0, true); // Yellow marker
                            kprint!(" > ");
                        } else {
                            kprint!("   ");
                        }
                        
                        tui_set_color(6, 0, false); // Cyan expr
                        kprint!("{}", h_expr);
                        tui_reset_color();
                        kprint!(" = ");
                        tui_set_color(2, 0, true); // Green result
                        kprint!("{}", h_res);
                        tui_reset_color();
                    }
                }
                
                // Help / Footer bar
                tui_set_cursor(22, 4);
                tui_set_color(8, 0, false); // Gray
                kprint!("{}", m.help_bar);
                tui_reset_color();
                
                // Set cursor position for hardware cursor
                let display_width = 72;
                let start_idx = if cursor >= display_width {
                    cursor - display_width + 1
                } else {
                    0
                };
                tui_set_cursor(4, 3 + (cursor - start_idx));
            }
            needs_redraw = false;
        }
        
        // Wait for key event
        let key = read_key_event();
        if key != KeyEvent::None {
            needs_redraw = true;
            
            if show_help {
                // Any key closes help modal
                show_help = false;
                continue;
            }
            
            match key {
                KeyEvent::Esc => {
                    if !input.is_empty() {
                        input.clear();
                        cursor = 0;
                        result.clear();
                        error = None;
                        error_position = None;
                        if history_browse.is_some() {
                            history_browse = None;
                            history_draft.clear();
                        }
                    } else {
                        // Exit calc TUI
                        unsafe { KERNEL_STATE.vga_color = original_color; }
                        vga_clear();
                        kprintln!("Exited TUI Calculator.");
                        return;
                    }
                }
                KeyEvent::Tab => {
                    lang = match lang {
                        Lang::En => Lang::Ru,
                        Lang::Ru => Lang::En,
                    };
                }
                KeyEvent::Char('?') => {
                    show_help = true;
                }
                KeyEvent::Char(c) => {
                    if c == '\x08' || c == '\x7f' {
                        if cursor > 0 {
                            if history_browse.is_some() {
                                history_browse = None;
                                history_draft.clear();
                            }
                            cursor -= 1;
                            input.remove(cursor);
                            result.clear();
                            error = None;
                            error_position = None;
                        }
                    } else if c == '\n' || c == '\r' {
                        if !input.trim().is_empty() {
                            match calc::evaluate(&input) {
                                Ok(val) => {
                                    let formatted = format_number(val);
                                    result = formatted.clone();
                                    error = None;
                                    error_position = None;
                                    
                                    let expr_to_save = input.trim().to_string();
                                    let is_dup = history.last().map_or(false, |(e, _)| e == &expr_to_save);
                                    if !is_dup {
                                        history.push((expr_to_save, formatted.clone()));
                                    }
                                    
                                    input = formatted;
                                    cursor = input.len();
                                    history_browse = None;
                                    history_draft.clear();
                                }
                                Err(e) => {
                                    error = Some(e.message);
                                    error_position = e.position;
                                    result.clear();
                                }
                            }
                        }
                    } else if c.is_ascii_graphic() || c == ' ' {
                        if history_browse.is_some() {
                            history_browse = None;
                            history_draft.clear();
                        }
                        if input.len() < 256 {
                            input.insert(cursor, c);
                            cursor += 1;
                            result.clear();
                            error = None;
                            error_position = None;
                        }
                    }
                }
                KeyEvent::Left => {
                    if cursor > 0 {
                        cursor -= 1;
                    }
                }
                KeyEvent::Right => {
                    if cursor < input.len() {
                        cursor += 1;
                    }
                }
                KeyEvent::Up => {
                    if !history.is_empty() {
                        match history_browse {
                            None => {
                                history_draft = input.clone();
                                history_browse = Some(0);
                                let (expr, _) = &history[history.len() - 1];
                                input = expr.clone();
                                cursor = input.len();
                                result.clear();
                                error = None;
                                error_position = None;
                            }
                            Some(idx) if idx + 1 < history.len() => {
                                let new_idx = idx + 1;
                                history_browse = Some(new_idx);
                                let (expr, _) = &history[history.len() - 1 - new_idx];
                                input = expr.clone();
                                cursor = input.len();
                                result.clear();
                                error = None;
                                error_position = None;
                            }
                            _ => {}
                        }
                    }
                }
                KeyEvent::Down => {
                    match history_browse {
                        None => {}
                        Some(0) => {
                            history_browse = None;
                            input = history_draft.clone();
                            history_draft.clear();
                            cursor = input.len();
                            result.clear();
                            error = None;
                            error_position = None;
                        }
                        Some(idx) => {
                            let new_idx = idx - 1;
                            history_browse = Some(new_idx);
                            let (expr, _) = &history[history.len() - 1 - new_idx];
                            input = expr.clone();
                            cursor = input.len();
                            result.clear();
                            error = None;
                            error_position = None;
                        }
                    }
                }
                _ => {}
            }
        } else {
            // Wait for next interrupt
            unsafe { core::arch::asm!("sti; hlt") };
        }
    }
}

// ponytail: temporarily disabled until kernel recompilation works
fn cmd_calc(args: &[&str]) {
    if args.len() >= 2 {
        let expr = args[1..].join(" ");
        match calc::evaluate(&expr) {
            Ok(val) => {
                let s = format_number(val);
                kprintln!("= {}", s);
            }
            Err(e) => {
                kprintln!("Error: {}", e.message);
            }
        }
        return;
    }

    run_calc_tui();
}

fn cmd_dev_io(args: &[&str]) {
    if args.len() < 3 {
        kprintln!("Usage: io <in|out> <port> [value]");
        return;
    }
    let port = parse_hex(args[2]);
    if port == 0 && args[2] != "0" && args[2] != "0x0" {
        kprintln!("Invalid port");
        return;
    }
    if args[1] == "in" {
        let val = crate::inb(port as u16);
        kprintln!("IN {:#X}: {:#X}", port, val);
    } else if args[1] == "out" {
        if args.len() < 4 {
            kprintln!("Usage: io out <port> <value>");
            return;
        }
        let val = parse_hex(args[3]);
        crate::outb(port as u16, val as u8);
        kprintln!("OUT {:#X} <- {:#X}", port, val);
    }
}

fn cmd_help() {
    kprintln!("DeltaCore Shell - Available commands:");
    kprintln!("  info          - Show system information");
    kprintln!("  time          - Show RTC time");
    kprintln!("  calc [expr]   - Interactive TUI Calculator (run with expression for CLI mode)");
    kprintln!("  sysmon        - Real-time System Monitor (TUI)");
    kprintln!("  dev           - Toggle developer mode");
    kprintln!("  clear         - Clear screen");
    kprintln!("  help          - Show this help");
    kprintln!("  reboot        - Reboot system");
    if unsafe { DEV_MODE } {
        vga_set_color(0x0A, 0x00);
        kprintln!("");
        kprintln!("[DEV] Developer commands:");
        kprintln!("  mem <addr>    - Dump memory at address");
        kprintln!("  regs          - Show CPU registers (CR0-CR4)");
        kprintln!("  io <in|out> <port> [val] - I/O port access");
        kprintln!("  pmm           - PMM status");
        kprintln!("  dev           - Turn off developer mode");
        vga_set_color(0x0F, 0x00);
    }
}

fn cmd_clear() {
    vga_clear();
}

fn cmd_reboot() {
    crate::outb(0x64, 0xFE);
}

fn cmd_dev_pmm() {
    unsafe {
        if let Some(ref pmm) = KERNEL_STATE.pmm {
            kprintln!("PMM Status:");
            kprintln!("  Total pages:   {}", pmm.total_pages());
            kprintln!("  Free pages:    {}", pmm.available_pages());
            kprintln!("  Used pages:    {}", pmm.used_pages());
            kprintln!("  Free memory:   {} KB", pmm.free_memory() / 1024);
            kprintln!("  Used memory:   {} KB", pmm.used_memory() / 1024);
        } else {
            kprintln!("PMM not initialized");
        }
    }
}

fn parse_hex(s: &str) -> usize {
    let s = s.strip_prefix("0x").unwrap_or(s);
    let s = s.strip_prefix("0X").unwrap_or(s);
    let mut result: usize = 0;
    for ch in s.chars() {
        result *= 16;
        match ch {
            '0'..='9' => result += (ch as usize) - ('0' as usize),
            'a'..='f' => result += (ch as usize) - ('a' as usize) + 10,
            'A'..='F' => result += (ch as usize) - ('A' as usize) + 10,
            _ => return 0,
        }
    }
    result
}

// TUI Drawing Helpers in kernel space
fn tui_set_cursor(row: usize, col: usize) {
    kprint!("\x1b[{};{}H", row + 1, col + 1);
}

fn tui_set_color(fg: u8, bg: u8, bold: bool) {
    if bold {
        kprint!("\x1b[1;{};{}m", 30 + (fg & 7), 40 + (bg & 7));
    } else {
        kprint!("\x1b[0;{};{}m", 30 + (fg & 7), 40 + (bg & 7));
    }
}

fn tui_reset_color() {
    kprint!("\x1b[0m");
}

fn tui_draw_double_box(row: usize, col: usize, w: usize, h: usize, title: &str) {
    tui_set_cursor(row, col);
    kprint!("╔");
    for _ in 0..(w - 2) { kprint!("═"); }
    kprint!("╗");

    for r in 1..(h - 1) {
        tui_set_cursor(row + r, col);
        kprint!("║");
        tui_set_cursor(row + r, col + w - 1);
        kprint!("║");
    }

    tui_set_cursor(row + h - 1, col);
    kprint!("╚");
    for _ in 0..(w - 2) { kprint!("═"); }
    kprint!("╝");

    if !title.is_empty() {
        tui_set_cursor(row, col + (w - title.len() - 4) / 2);
        kprint!("╢ {} ╟", title);
    }
}

fn tui_draw_box(row: usize, col: usize, w: usize, h: usize, title: &str) {
    tui_set_cursor(row, col);
    kprint!("┌");
    for _ in 0..(w - 2) { kprint!("─"); }
    kprint!("┐");

    for r in 1..(h - 1) {
        tui_set_cursor(row + r, col);
        kprint!("│");
        tui_set_cursor(row + r, col + w - 1);
        kprint!("│");
    }

    tui_set_cursor(row + h - 1, col);
    kprint!("└");
    for _ in 0..(w - 2) { kprint!("─"); }
    kprint!("┘");

    if !title.is_empty() {
        tui_set_cursor(row, col + (w - title.len() - 4) / 2);
        kprint!("┤ {} ├", title);
    }
}

#[derive(PartialEq, Clone, Copy)]
enum KeyEvent {
    Char(char),
    Up,
    Down,
    Right,
    Left,
    Esc,
    Tab,
    None,
}

fn has_input_char() -> bool {
    interrupts::keyboard_has_data() || serial_has_data()
}

fn read_input_char() -> u8 {
    if interrupts::keyboard_has_data() {
        interrupts::keyboard_read_char()
    } else if serial_has_data() {
        let ch = serial_read_char();
        if ch == b'\r' {
            b'\n'
        } else {
            ch
        }
    } else {
        0
    }
}

fn read_key_event() -> KeyEvent {
    if !has_input_char() {
        return KeyEvent::None;
    }
    let ch = read_input_char();
    if ch == 27 {
        let mut loop_count = 0;
        while !has_input_char() && loop_count < 1000 {
            loop_count += 1;
        }
        if has_input_char() {
            let ch2 = read_input_char();
            if ch2 == b'[' {
                let mut loop_count2 = 0;
                while !has_input_char() && loop_count2 < 1000 {
                    loop_count2 += 1;
                }
                if has_input_char() {
                    let ch3 = read_input_char();
                    match ch3 {
                        b'A' => return KeyEvent::Up,
                        b'B' => return KeyEvent::Down,
                        b'C' => return KeyEvent::Right,
                        b'D' => return KeyEvent::Left,
                        _ => return KeyEvent::Char(ch3 as char),
                    }
                }
            }
        }
        return KeyEvent::Esc;
    }
    if ch == b'\t' {
        return KeyEvent::Tab;
    }
    KeyEvent::Char(ch as char)
}

fn cmd_sysmon() {
    let original_color = unsafe { KERNEL_STATE.vga_color };
    vga_clear();
    
    let mut current_tab = 0;
    let mut last_sec = 99;
    
    loop {
        tui_draw_double_box(0, 0, 80, 24, "DeltaOS System Monitor v1.0");
        
        tui_set_cursor(1, 2);
        kprint!("Tabs: ");
        
        if current_tab == 0 {
            tui_set_color(0, 3, true);
            kprint!(" [1] SYSTEM ");
        } else {
            tui_set_color(7, 0, false);
            kprint!(" [1] SYSTEM ");
        }
        tui_reset_color();
        kprint!("  ");

        if current_tab == 1 {
            tui_set_color(0, 3, true);
            kprint!(" [2] MEMORY ");
        } else {
            tui_set_color(7, 0, false);
            kprint!(" [2] MEMORY ");
        }
        tui_reset_color();
        kprint!("  ");

        if current_tab == 2 {
            tui_set_color(0, 3, true);
            kprint!(" [3] TASKS ");
        } else {
            tui_set_color(7, 0, false);
            kprint!(" [3] TASKS ");
        }
        tui_reset_color();
        
        tui_set_cursor(1, 48);
        tui_set_color(8, 0, false);
        kprint!("(Use 1-3, Arrows/Tab, 'q' to quit)");
        tui_reset_color();

        tui_set_cursor(2, 0);
        kprint!("╠══════════════════════════════════════════════════════════════════════════════╣");

        tui_set_cursor(22, 0);
        kprint!("╠══════════════════════════════════════════════════════════════════════════════╣");
        tui_set_cursor(24, 2);
        tui_set_color(14, 0, true);
        kprint!("Press 'q' or 'ESC' to exit");
        tui_reset_color();
        tui_set_cursor(24, 40);
        kprint!("| Status: Running in 64-bit Long Mode");

        let (sec, min, hour, day, month, year) = read_rtc();
        tui_set_cursor(0, 52);
        tui_set_color(10, 0, true);
        kprint!("RTC: 20{:02}-{:02}-{:02} {:02}:{:02}:{:02}", year, month, day, hour, min, sec);
        tui_reset_color();

        match current_tab {
            0 => {
                tui_draw_box(3, 2, 36, 12, "OS Architecture");
                tui_set_cursor(5, 4);
                kprint!("OS Name:      DeltaSystem");
                tui_set_cursor(6, 4);
                kprint!("Kernel:       DeltaCore");
                tui_set_cursor(7, 4);
                kprint!("Version:      v0.1.0");
                tui_set_cursor(8, 4);
                kprint!("Language:     Rust (#![no_std])");
                tui_set_cursor(9, 4);
                kprint!("Boot Mode:    Multiboot2 (EFI)");
                tui_set_cursor(10, 4);
                kprint!("Scheduler:    Round-Robin");
                tui_set_cursor(11, 4);
                kprint!("VFS Status:   Active");

                tui_draw_box(3, 40, 38, 12, "CPU & System Registers");
                let mut cr0: u64 = 0;
                let mut cr2: u64 = 0;
                let mut cr3: u64 = 0;
                let mut cr4: u64 = 0;
                unsafe {
                    core::arch::asm!("mov {}, cr0", out(reg) cr0, options(nomem, nostack));
                    core::arch::asm!("mov {}, cr2", out(reg) cr2, options(nomem, nostack));
                    core::arch::asm!("mov {}, cr3", out(reg) cr3, options(nomem, nostack));
                    core::arch::asm!("mov {}, cr4", out(reg) cr4, options(nomem, nostack));
                }
                tui_set_cursor(5, 42);
                kprint!("CR0:  0x{:016X}", cr0);
                tui_set_cursor(6, 42);
                kprint!("CR2:  0x{:016X}", cr2);
                tui_set_cursor(7, 42);
                kprint!("CR3:  0x{:016X}", cr3);
                tui_set_cursor(8, 42);
                kprint!("CR4:  0x{:016X}", cr4);
                tui_set_cursor(9, 42);
                kprint!("Mode: 64-bit Enabled");

                tui_draw_box(15, 2, 76, 7, "System Environment");
                tui_set_cursor(17, 4);
                let dev_mode_str = unsafe { if DEV_MODE { "ENABLED (root privilege)" } else { "DISABLED (user privilege)" } };
                kprint!("Developer Mode:      {}", dev_mode_str);
                tui_set_cursor(18, 4);
                let kend = get_kernel_end();
                kprint!("Kernel Binary End:   0x{:016X}", kend);
                tui_set_cursor(19, 4);
                kprint!("Keyboard Queue:      PS/2 Driver active, Ring Buffer 256 bytes");
            }
            1 => {
                tui_draw_box(3, 2, 76, 9, "Physical Memory Manager (PMM)");
                unsafe {
                    if let Some(ref pmm) = KERNEL_STATE.pmm {
                        let total = pmm.total_pages();
                        let free = pmm.available_pages();
                        let used = pmm.used_pages();
                        let total_mb = total * 4096 / 1024 / 1024;
                        let free_mb = free * 4096 / 1024 / 1024;
                        let used_mb = used * 4096 / 1024 / 1024;
                        
                        tui_set_cursor(5, 4);
                        kprint!("Total RAM:    {} MB ({} pages)", total_mb, total);
                        tui_set_cursor(6, 4);
                        kprint!("Used RAM:     {} MB ({} pages)", used_mb, used);
                        tui_set_cursor(7, 4);
                        kprint!("Free RAM:     {} MB ({} pages)", free_mb, free);

                        tui_set_cursor(9, 4);
                        kprint!("RAM Usage: [");
                        let bar_width = 45;
                        let used_blocks = if total > 0 { (used * bar_width) / total } else { 0 };
                        tui_set_color(12, 0, true);
                        for _ in 0..used_blocks {
                            kprint!("█");
                        }
                        tui_set_color(8, 0, false);
                        for _ in used_blocks..bar_width {
                            kprint!("░");
                        }
                        tui_reset_color();
                        let percent = if total > 0 { (used * 100) / total } else { 0 };
                        kprint!("] {}%", percent);
                    } else {
                        tui_set_cursor(5, 4);
                        kprint!("PMM not initialized!");
                    }
                }

                tui_draw_box(12, 2, 76, 10, "Kernel Heap (Slab Allocator)");
                tui_set_cursor(14, 4);
                kprint!("Heap Range:   0x{:08X} - 0x{:08X}", HEAP_BASE, HEAP_BASE + HEAP_SIZE);
                tui_set_cursor(15, 4);
                kprint!("Heap Size:    {} KB ({} MB)", HEAP_SIZE / 1024, HEAP_SIZE / 1024 / 1024);
                tui_set_cursor(16, 4);
                kprint!("Slabs:        10 memory classes (from 8 bytes to 8 KB)");
                tui_set_cursor(17, 4);
                kprint!("Policy:       Best-fit allocation with preemptive defragmentation");
            }
            2 => {
                tui_draw_box(3, 2, 76, 19, "Active Tasks (Scheduler)");
                tui_set_cursor(5, 4);
                tui_set_color(11, 0, true);
                kprint!(" ID   NAME                 STATE          PRIORITY       TYPE");
                tui_set_cursor(6, 4);
                kprint!("──── ──────────────────── ────────────── ────────────── ────────");
                tui_reset_color();

                unsafe {
                    if let Some(ref sched) = KERNEL_STATE.scheduler {
                        let tasks = sched.list_tasks();
                        let mut row_offset = 7;
                        
                        tui_set_cursor(18, 4);
                        kprint!("Total Task Count: {}", tasks.len());
                        tui_set_cursor(19, 4);
                        kprint!("Ready Queue Size: {}", sched.ready_count());
                        
                        for (i, t) in tasks.iter().enumerate() {
                            if i >= 10 {
                                break;
                            }
                            tui_set_cursor(row_offset, 4);
                            
                            let state_str = match t.state {
                                sched::task::TaskState::Ready => "Ready",
                                sched::task::TaskState::Running => "Running",
                                sched::task::TaskState::Blocked => "Blocked",
                                sched::task::TaskState::Terminated => "Terminated",
                            };
                            
                            let prio_str = match t.priority {
                                sched::task::TaskPriority::Low => "Low",
                                sched::task::TaskPriority::Normal => "Normal",
                                sched::task::TaskPriority::High => "High",
                                sched::task::TaskPriority::RealTime => "RealTime",
                            };

                            let type_str = match t.task_type {
                                sched::task::TaskType::Kernel => "Kernel",
                                sched::task::TaskType::User => "User",
                            };

                            if t.state == sched::task::TaskState::Running {
                                tui_set_color(10, 0, true);
                            }

                            kprint!(" {:<4} {:<20} {:<14} {:<14} {:<8}", t.id, t.name, state_str, prio_str, type_str);
                            tui_reset_color();
                            
                            row_offset += 1;
                        }
                    } else {
                        tui_set_cursor(7, 4);
                        kprint!("Scheduler not initialized!");
                    }
                }
            }
            _ => {}
        }

        loop {
            let key = read_key_event();
            match key {
                KeyEvent::Esc | KeyEvent::Char('q') | KeyEvent::Char('Q') => {
                    unsafe { KERNEL_STATE.vga_color = original_color; }
                    vga_clear();
                    kprintln!("Exited System Monitor.");
                    return;
                }
                KeyEvent::Left => {
                    current_tab = if current_tab == 0 { 2 } else { current_tab - 1 };
                    vga_clear();
                    break;
                }
                KeyEvent::Right | KeyEvent::Tab => {
                    current_tab = (current_tab + 1) % 3;
                    vga_clear();
                    break;
                }
                KeyEvent::Char('1') => {
                    current_tab = 0;
                    vga_clear();
                    break;
                }
                KeyEvent::Char('2') => {
                    current_tab = 1;
                    vga_clear();
                    break;
                }
                KeyEvent::Char('3') => {
                    current_tab = 2;
                    vga_clear();
                    break;
                }
                _ => {}
            }

            let (sec, _, _, _, _, _) = read_rtc();
            if sec != last_sec {
                last_sec = sec;
                break;
            }

            unsafe { core::arch::asm!("sti; hlt") };
        }
    }
}

fn execute_command(input: &str) {
    let input = input.trim();
    if input.is_empty() {
        return;
    }

    let parts: alloc::vec::Vec<&str> = input.split(' ').filter(|s| !s.is_empty()).collect();
    if parts.is_empty() {
        return;
    }

    let cmd = parts[0];
    let args = &parts[1..];

    match cmd {
        "info" => cmd_info(),
        "time" => cmd_time(),
        "dev" => cmd_dev(),
        "help" => cmd_help(),
        "clear" => cmd_clear(),
        "reboot" => cmd_reboot(),
        "sysmon" => cmd_sysmon(),
        "mem" => {
            if unsafe { DEV_MODE } { cmd_dev_mem(args) } else { kprintln!("Unknown command: {}", cmd) }
        }
        "regs" => {
            if unsafe { DEV_MODE } { cmd_dev_regs() } else { kprintln!("Unknown command: {}", cmd) }
        }
        "io" => {
            if unsafe { DEV_MODE } { cmd_dev_io(args) } else { kprintln!("Unknown command: {}", cmd) }
        }
        "pmm" => {
            if unsafe { DEV_MODE } { cmd_dev_pmm() } else { kprintln!("Unknown command: {}", cmd) }
        }
        "calc" => cmd_calc(args),
        _ => kprintln!("Unknown command: {}", cmd),
    }
}

fn shell() {
    kprintln!("");
    kprintln!("DeltaCore Shell v0.1.0");
    kprintln!("Type 'help' for available commands.");
    kprintln!("");

    let mut input_buf: [u8; 256] = [0; 256];

    loop {
        if unsafe { DEV_MODE } {
            vga_set_color(0x0A, 0x00);
        }
        kprint!("deltaos> ");
        vga_set_color(0x0F, 0x00);

        let mut input_pos: usize = 0;
        input_buf[0] = 0;

        loop {
            unsafe { core::arch::asm!("sti; hlt") };

            if has_input_char() {
                let ch = read_input_char();

                if ch == b'\n' {
                    kprintln!("");
                    input_buf[input_pos] = 0;
                    let input_str = unsafe { core::str::from_utf8_unchecked(&input_buf[..input_pos]) };
                    execute_command(input_str);
                    break;
                } else if ch == 8 || ch == 127 {
                    if input_pos > 0 {
                        input_pos -= 1;
                        input_buf[input_pos] = 0;
                        vga_print_char(8);
                        vga_print_char(b' ');
                        vga_print_char(8);
                    }
                } else if ch >= 32 && input_pos < 255 {
                    input_buf[input_pos] = ch;
                    input_pos += 1;
                    vga_print_char(ch);
                }
            }
        }
    }
}

fn get_kernel_end() -> usize {
    extern "C" {
        static _kernel_end: u8;
    }
    unsafe { (&_kernel_end) as *const u8 as usize }
}

fn init_pic() {
    crate::outb(0x20, 0x11);
    crate::outb(0xA0, 0x11);
    crate::outb(0x21, 0x20);
    crate::outb(0xA1, 0x28);
    crate::outb(0x21, 0x04);
    crate::outb(0xA1, 0x02);
    crate::outb(0x21, 0x01);
    crate::outb(0xA1, 0x01);
    crate::outb(0x21, 0xFC);
    crate::outb(0xA1, 0xFF);
}

// Force kernel_main to be included in the static library
#[used]
#[no_mangle]
pub static KERNEL_MAIN_PTR: extern "C" fn(u64) -> ! = kernel_main;

#[no_mangle]
#[inline(never)]
pub extern "C" fn kernel_main(magic: u64) -> ! {
    // Initialize COM1 serial port (0x3F8)
    outb(0x3F9, 0x00); // disable interrupts
    outb(0x3FB, 0x80); // enable DLAB
    outb(0x3F8, 0x03); // divisor low (38400 baud)
    outb(0x3F9, 0x00); // divisor high
    outb(0x3FB, 0x03); // 8 bits, no parity, one stop bit
    outb(0x3FA, 0xC7); // enable FIFO, clear, 14-byte threshold
    outb(0x3FC, 0x0B); // IRQs enabled, RTS/DSR set
    vga_clear();

    if magic != 0x36D76289 {
        kprintln!("[PANIC] Invalid multiboot2 magic: {:#X}", magic);
        kprintln!("[PANIC] Expected: 0x36D76289");
        loop { unsafe { core::arch::asm!("hlt") }; }
    }
    kprintln!("[BOOT] Multiboot2 magic validated: {:#X}", magic);

    kprintln!("[INIT] Initializing GDT...");
    unsafe { arch::gdt::init(); }
    kprintln!("[INIT] GDT configured");

    kprintln!("[INIT] Remapping PIC...");
    init_pic();
    kprintln!("[INIT] PIC remapped");

    kprintln!("[INIT] Setting up IDT...");
    unsafe { arch::idt::init(); }
    kprintln!("[INIT] IDT configured");

    kprintln!("[INIT] Initializing interrupt handlers...");
    interrupts::init();
    kprintln!("[INIT] Interrupt handlers ready");

    kprintln!("[INIT] Enabling interrupts...");
    unsafe { core::arch::asm!("sti") };
    kprintln!("[INIT] Interrupts enabled");

    kprintln!("[INIT] Initializing Physical Memory Manager...");
    let pmm = unsafe { Pmm::new(0x100000, 64 * 1024 * 1024 * 1024) };
    unsafe { KERNEL_STATE.pmm = Some(pmm); }
    kprintln!("[INIT] PMM initialized");

    kprintln!("[INIT] Initializing Virtual Memory Manager...");
    let vmm = unsafe { Vmm::new() };
    unsafe { KERNEL_STATE.vmm = Some(vmm); }
    kprintln!("[INIT] VMM initialized");

    kprintln!("[INIT] Initializing kernel heap...");
    unsafe { KernelHeap::init(HEAP_BASE, HEAP_SIZE); }
    kprintln!("[INIT] Kernel heap initialized");

    kprintln!("[INIT] Initializing VFS...");
    let vfs = Vfs::new();
    unsafe { KERNEL_STATE.vfs = Some(vfs); }
    kprintln!("[INIT] VFS initialized");

    kprintln!("[INIT] Mounting FAT32 partition...");
    {
        let vfs_ref = unsafe { KERNEL_STATE.vfs.as_mut().unwrap() };
        if let Err(e) = fs::fat32::mount_fat32(vfs_ref) {
            kprintln!("[WARN] FAT32 mount failed: {:?}", e);
        } else {
            kprintln!("[INIT] FAT32 partition mounted at /");
        }
    }

    kprintln!("[INIT] Initializing module system...");
    let module_mgr = ModuleManager::new();
    unsafe { KERNEL_STATE.module_manager = Some(module_mgr); }
    kprintln!("[INIT] Module system ready");

    kprintln!("[INIT] Initializing scheduler...");
    let scheduler = Scheduler::new();
    unsafe { KERNEL_STATE.scheduler = Some(scheduler); }
    kprintln!("[INIT] Scheduler initialized");

    kprintln!("[INIT] Setting up system call interface...");
    syscall::init();
    kprintln!("[INIT] Syscall interface active");

    kprintln!("");
    kprintln!("========================================");
    kprintln!("  DeltaCore kernel initialized!");
    kprintln!("  All subsystems online.");
    kprintln!("========================================");
    kprintln!("");

    shell();
    loop {
        unsafe { core::arch::asm!("hlt") };
    }
}

#[panic_handler]
fn panic(info: &PanicInfo) -> ! {
    vga_set_color(0x0F, 0x04);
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
