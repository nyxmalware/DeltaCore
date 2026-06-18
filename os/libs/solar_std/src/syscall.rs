use core::arch::asm;

#[repr(u64)]
pub enum SyscallNumber {
    Read = 0,
    Write = 1,
    Open = 2,
    Close = 3,
    Seek = 4,
    Stat = 5,
    Mkdir = 6,
    Unlink = 7,
    Getdents = 8,
    Mount = 10,
    Umount = 11,
    Clone = 20,
    Exit = 21,
    Waitpid = 22,
    Getpid = 23,
    Yield = 24,
    Mmap = 30,
    Munmap = 31,
    Print = 100,
    Readline = 101,
    Sysinfo = 200,
}

#[inline]
pub unsafe fn syscall1(nr: u64, arg1: u64) -> i64 {
    let ret: i64;
    asm!(
        "syscall",
        inlateout("rax") nr => ret,
        in("rdi") arg1,
        out("rcx") _, out("r11") _,
        options(nostack, preserves_flags)
    );
    ret
}

#[inline]
pub unsafe fn syscall3(nr: u64, arg1: u64, arg2: u64, arg3: u64) -> i64 {
    let ret: i64;
    asm!(
        "syscall",
        inlateout("rax") nr => ret,
        in("rdi") arg1,
        in("rsi") arg2,
        in("rdx") arg3,
        out("rcx") _, out("r11") _,
        options(nostack, preserves_flags)
    );
    ret
}

#[inline]
pub fn sys_print(buf: *const u8, len: usize) -> i64 {
    unsafe { syscall3(SyscallNumber::Print as u64, buf as u64, len as u64, 0) }
}

#[inline]
pub fn sys_exit(code: i32) -> ! {
    unsafe {
        syscall1(SyscallNumber::Exit as u64, code as u64);
    }
    loop {
        unsafe { asm!("hlt", options(nostack, nomem)) };
    }
}

#[inline]
pub fn sys_yield() -> i64 {
    unsafe { syscall1(SyscallNumber::Yield as u64, 0) }
}

#[inline]
pub fn sys_getpid() -> i64 {
    unsafe { syscall1(SyscallNumber::Getpid as u64, 0) }
}

#[inline]
pub fn sys_read_byte() -> u8 {
    unsafe {
        let mut buf = [0u8; 1];
        let ret = syscall3(SyscallNumber::Read as u64, 0, buf.as_mut_ptr() as u64, 1);
        if ret > 0 {
            buf[0]
        } else {
            0
        }
    }
}
