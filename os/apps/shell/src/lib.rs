#![no_std]

use solar_std::{print, println};

fn read_line(buf: &mut [u8]) -> &str {
    let mut i = 0usize;
    loop {
        let c = solar_std::syscall::sys_read_byte();
        if c == b'\n' || c == b'\r' {
            break;
        }
        if c == 0x08 || c == 0x7F {
            if i > 0 {
                i -= 1;
                buf[i] = 0;
                print!("\x08 \x08");
            }
            continue;
        }
        if i < 255 {
            buf[i] = c;
            i += 1;
            solar_std::syscall::sys_print(core::ptr::addr_of!(c), 1);
        }
    }
    buf[i] = 0;
    let slice = &buf[..i];
    unsafe { core::str::from_utf8_unchecked(slice) }
}

extern "C" {
    fn run_calculator();
}

fn cmd_eq(cmd: &str, pat: &str) -> bool {
    cmd.len() == pat.len() && cmd.as_bytes() == pat.as_bytes()
}

#[no_mangle]
pub extern "C" fn solar_shell_start() -> ! {
    let mut line_buf = [0u8; 256];
    println!("SolarOS Shell");
    println!("Type 'help' for commands.");
    loop {
        print!("$ ");
        let line = read_line(&mut line_buf);
        println!();
        if line.is_empty() {
            continue;
        }
        if cmd_eq(line, "help") {
            println!("help    - show this message");
            println!("about   - system info");
            println!("calc    - interactive TUI calculator");
            println!("clear   - clear screen");
            println!("exit    - exit shell");
        } else if cmd_eq(line, "about") {
            println!("SolarOS / DeltaSystem v2.0");
        } else if cmd_eq(line, "calc") {
            unsafe { run_calculator(); }
        } else if cmd_eq(line, "clear") {
            for _ in 0..50 {
                println!();
            }
        } else if cmd_eq(line, "exit") {
            solar_std::syscall::sys_exit(0);
        } else {
            print!("Unknown command: ");
            println!("{}", line);
        }
    }
}
