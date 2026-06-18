#![no_std]

use solar_std::println;

#[no_mangle]
pub extern "C" fn solar_about_start() -> ! {
    println!("================================");
    println!("  SolarOS / DeltaSystem");
    println!("  Version 2.0");
    println!("  Built on DeltaCore kernel");
    println!("================================");
    solar_std::syscall::sys_exit(0);
}
