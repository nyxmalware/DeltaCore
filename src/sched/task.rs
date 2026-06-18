use alloc::string::String;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicU64, Ordering};
use crate::VirtAddr;

static NEXT_TASK_ID: AtomicU64 = AtomicU64::new(1);

pub const TASK_STACK_SIZE: usize = 64 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaskState {
    Ready,
    Running,
    Blocked,
    Terminated,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum TaskPriority {
    Low = 0,
    Normal = 1,
    High = 2,
    RealTime = 3,
}

impl Default for TaskPriority {
    fn default() -> Self {
        TaskPriority::Normal
    }
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct SavedRegisters {
    pub rbx: u64,
    pub rbp: u64,
    pub r12: u64,
    pub r13: u64,
    pub r14: u64,
    pub r15: u64,
    pub rsp: u64,
}

impl Default for SavedRegisters {
    fn default() -> Self {
        SavedRegisters {
            rbx: 0,
            rbp: 0,
            r12: 0,
            r13: 0,
            r14: 0,
            r15: 0,
            rsp: 0,
        }
    }
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct InterruptContext {
    pub r15: u64,
    pub r14: u64,
    pub r13: u64,
    pub r12: u64,
    pub r11: u64,
    pub r10: u64,
    pub r9: u64,
    pub r8: u64,
    pub rbp: u64,
    pub rdi: u64,
    pub rsi: u64,
    pub rdx: u64,
    pub rcx: u64,
    pub rbx: u64,
    pub rax: u64,
    pub error_code: u64,
    pub rip: u64,
    pub cs: u64,
    pub rflags: u64,
    pub rsp: u64,
    pub ss: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaskType {
    Kernel,
    User,
}

#[repr(C)]
pub struct Task {
    pub id: u64,
    pub name: String,
    pub regs: SavedRegisters,
    pub state: TaskState,
    pub priority: TaskPriority,
    pub task_type: TaskType,
    pub stack_top: VirtAddr,
    pub kernel_stack: VirtAddr,
    pub entry_point: VirtAddr,
    pub time_slice: u64,
    pub default_time_slice: u64,
    pub exit_code: i64,
    pub parent_id: Option<u64>,
    pub children: Vec<u64>,
    pub pml4_addr: u64,
    pub joining: bool,
}

impl Task {
    pub fn new_kernel(entry: VirtAddr, name: &str) -> Self {
        let id = NEXT_TASK_ID.fetch_add(1, Ordering::SeqCst);
        let stack_top = Self::alloc_stack(TASK_STACK_SIZE);

        let regs = SavedRegisters {
            rsp: stack_top as u64,
            rbp: stack_top as u64,
            ..SavedRegisters::default()
        };

        Task {
            id,
            name: String::from(name),
            regs,
            state: TaskState::Ready,
            priority: TaskPriority::Normal,
            task_type: TaskType::Kernel,
            stack_top,
            kernel_stack: stack_top,
            entry_point: entry,
            time_slice: 10,
            default_time_slice: 10,
            exit_code: 0,
            parent_id: None,
            children: Vec::new(),
            pml4_addr: 0,
            joining: false,
        }
    }

    pub fn new_user(entry: VirtAddr, name: &str) -> Self {
        let id = NEXT_TASK_ID.fetch_add(1, Ordering::SeqCst);
        let user_stack = Self::alloc_stack(TASK_STACK_SIZE);
        let kernel_stack = Self::alloc_stack(TASK_STACK_SIZE);

        let regs = SavedRegisters {
            rsp: user_stack as u64,
            rbp: user_stack as u64,
            ..SavedRegisters::default()
        };

        Task {
            id,
            name: String::from(name),
            regs,
            state: TaskState::Ready,
            priority: TaskPriority::Normal,
            task_type: TaskType::User,
            stack_top: user_stack,
            kernel_stack,
            entry_point: entry,
            time_slice: 10,
            default_time_slice: 10,
            exit_code: 0,
            parent_id: None,
            children: Vec::new(),
            pml4_addr: 0,
            joining: false,
        }
    }

    fn alloc_stack(size: usize) -> VirtAddr {
        static mut NEXT_STACK: usize = 0x800000;
        unsafe {
            let addr = NEXT_STACK;
            NEXT_STACK += size;
            core::ptr::write_bytes(addr as *mut u8, 0, size);
            addr + size
        }
    }

    pub fn setup_initial_stack(&mut self) {
        unsafe {
            self.regs.rsp -= 8;
            core::ptr::write(self.regs.rsp as *mut u64, self.entry_point as u64);
            self.regs.rsp -= 8;
            core::ptr::write(self.regs.rsp as *mut u64, task_entry_wrapper as u64);
        }
    }

    pub fn priority_value(&self) -> u8 {
        self.priority as u8
    }

    pub fn set_time_slice(&mut self, slices: u64) {
        self.time_slice = slices;
        self.default_time_slice = slices;
    }

    pub fn reset_time_slice(&mut self) {
        self.time_slice = self.default_time_slice;
    }
}

extern "C" fn task_entry_wrapper() {
    loop {
        unsafe { core::arch::asm!("hlt") };
    }
}

fn task_entry_trampoline() -> ! {
    loop {
        unsafe { core::arch::asm!("hlt") };
    }
}
