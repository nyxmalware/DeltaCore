#![no_std]

use solar_std::println;

#[no_mangle]
pub extern "C" fn solar_gui_start() -> ! {
    println!("SolarOS GUI");
    println!("[Window Manager initializing...]");
    println!("TODO: framebuffer output, windows, taskbar");
    solar_std::syscall::sys_exit(0);
}
