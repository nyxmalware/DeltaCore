#![no_std]

pub mod syscall;
pub mod io;
pub mod tui;

use core::panic::PanicInfo;

#[cfg(not(test))]
#[panic_handler]
fn panic(info: &PanicInfo) -> ! {
    let msg = b"[panic] ";
    syscall::sys_print(msg.as_ptr(), msg.len());
    if let Some(loc) = info.location() {
        let file = loc.file();
        syscall::sys_print(file.as_ptr(), file.len());
        let line = loc.line();
        let mut buf = [0u8; 20];
        let s = u32_to_str(line, &mut buf);
        syscall::sys_print(s.as_ptr(), s.len());
    }
    syscall::sys_exit(1);
}

fn u32_to_str(mut n: u32, buf: &mut [u8]) -> &[u8] {
    if n == 0 {
        return b"0";
    }
    let mut i = buf.len();
    while n > 0 {
        i -= 1;
        buf[i] = b'0' + (n % 10) as u8;
        n /= 10;
    }
    &buf[i..]
}
