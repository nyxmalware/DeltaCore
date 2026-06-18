use alloc::collections::VecDeque;
use alloc::sync::Arc;
use alloc::vec::Vec;
use spin::Mutex;

use super::task::{Task, TaskState, TaskPriority, TaskType};
use crate::{VirtAddr, KernelResult, KernelError};

extern "C" {
    fn context_switch(current: *mut u8, next: *mut u8) -> ();
}

pub struct Scheduler {
    ready_queue: VecDeque<Arc<Mutex<Task>>>,
    current: Option<Arc<Mutex<Task>>>,
    all_tasks: Vec<Arc<Mutex<Task>>>,
    task_count: u64,
    tick_count: u64,
    need_reschedule: bool,
}

impl Scheduler {
    pub fn new() -> Self {
        Scheduler {
            ready_queue: VecDeque::new(),
            current: None,
            all_tasks: Vec::new(),
            task_count: 0,
            tick_count: 0,
            need_reschedule: false,
        }
    }

    pub fn create_kernel_task(&mut self, entry: VirtAddr, name: &str) -> u64 {
        let mut task = Task::new_kernel(entry, name);
        task.setup_initial_stack();
        let id = task.id;

        let arc_task = Arc::new(Mutex::new(task));
        self.ready_queue.push_back(Arc::clone(&arc_task));
        self.all_tasks.push(arc_task);
        self.task_count += 1;

        id
    }

    pub fn create_user_task(&mut self, entry: VirtAddr, name: &str) -> u64 {
        let mut task = Task::new_user(entry, name);
        task.setup_initial_stack();
        let id = task.id;

        let arc_task = Arc::new(Mutex::new(task));
        self.ready_queue.push_back(Arc::clone(&arc_task));
        self.all_tasks.push(arc_task);
        self.task_count += 1;

        id
    }

    pub fn tick(&mut self) {
        self.tick_count += 1;

        if let Some(ref current_arc) = self.current {
            let mut current = current_arc.lock();

            if current.state != TaskState::Running {
                return;
            }

            if current.time_slice > 0 {
                current.time_slice -= 1;
            }

            if current.time_slice == 0 {
                self.need_reschedule = true;
            }
        }

        if self.need_reschedule {
            self.schedule();
        }
    }

    pub fn schedule(&mut self) {
        self.need_reschedule = false;

        let current_arc = self.current.take();
        if let Some(ref arc) = current_arc {
            let mut task = arc.lock();
            if task.state == TaskState::Running {
                task.state = TaskState::Ready;
                task.reset_time_slice();
                drop(task);
                self.ready_queue.push_back(Arc::clone(arc));
            }
        }

        let next = self.pick_next_task();

        if let Some(next_arc) = next {
            {
                let mut next_task = next_arc.lock();
                next_task.state = TaskState::Running;
            }

            let should_switch = match &current_arc {
                Some(curr) => {
                    let curr_task = curr.lock();
                    let next_task = next_arc.lock();
                    curr_task.id != next_task.id
                }
                None => true,
            };

            self.current = Some(Arc::clone(&next_arc));

            if should_switch {
                self.do_context_switch(&current_arc, &next_arc);
            }
        } else {
            self.current = current_arc;
        }
    }

    fn pick_next_task(&mut self) -> Option<Arc<Mutex<Task>>> {
        if self.ready_queue.is_empty() {
            return None;
        }

        let mut best_idx = 0;
        let mut best_priority = TaskPriority::Low;

        for (idx, arc) in self.ready_queue.iter().enumerate() {
            let task = arc.lock();
            if task.state == TaskState::Ready && task.priority > best_priority {
                best_priority = task.priority;
                best_idx = idx;
            }
        }

        if self.ready_queue[best_idx].lock().state != TaskState::Ready {
            return None;
        }

        self.ready_queue.remove(best_idx)
    }

    fn do_context_switch(
        &mut self,
        current: &Option<Arc<Mutex<Task>>>,
        next: &Arc<Mutex<Task>>,
    ) {
        let current_regs_ptr = match current {
            Some(arc) => {
                let task = arc.lock();
                &task.regs as *const _ as *mut u8
            }
            None => core::ptr::null_mut(),
        };

        let next_regs_ptr = {
            let task = next.lock();
            &task.regs as *const _ as *mut u8
        };

        if !current_regs_ptr.is_null() {
            unsafe {
                context_switch(current_regs_ptr, next_regs_ptr);
            }
        }
    }

    pub fn block_current(&mut self, _reason: &str) {
        if let Some(ref arc) = self.current {
            let mut task = arc.lock();
            task.state = TaskState::Blocked;
            self.need_reschedule = true;
        }
    }

    pub fn unblock_task(&mut self, task_id: u64) -> KernelResult<()> {
        for arc in &self.all_tasks {
            let mut task = arc.lock();
            if task.id == task_id && task.state == TaskState::Blocked {
                task.state = TaskState::Ready;
                drop(task);
                self.ready_queue.push_back(Arc::clone(arc));
                self.need_reschedule = true;
                return Ok(());
            }
        }
        Err(KernelError::ModuleNotFound)
    }

    pub fn terminate_current(&mut self, exit_code: i64) {
        if let Some(ref arc) = self.current {
            let mut task = arc.lock();
            task.state = TaskState::Terminated;
            task.exit_code = exit_code;
        }
        self.need_reschedule = true;
        self.schedule();
    }

    pub fn terminate_task(&mut self, task_id: u64, exit_code: i64) -> KernelResult<()> {
        for arc in &self.all_tasks {
            let mut task = arc.lock();
            if task.id == task_id {
                task.state = TaskState::Terminated;
                task.exit_code = exit_code;
                drop(task);
                self.need_reschedule = true;
                return Ok(());
            }
        }
        Err(KernelError::ModuleNotFound)
    }

    pub fn current_task_id(&self) -> Option<u64> {
        self.current.as_ref().map(|arc| arc.lock().id)
    }

    pub fn current_task_name(&self) -> Option<alloc::string::String> {
        self.current.as_ref().map(|arc| arc.lock().name.clone())
    }

    pub fn task_count(&self) -> u64 {
        self.task_count
    }

    pub fn ready_count(&self) -> usize {
        self.ready_queue.len()
    }

    pub fn yield_current(&mut self) {
        self.need_reschedule = true;
        self.schedule();
    }

    pub fn create_idle_task(&mut self) -> u64 {
        let id = self.create_kernel_task(idle_task as usize, "idle");
        id
    }

    pub fn get_task_info(&self, task_id: u64) -> Option<TaskInfo> {
        for arc in &self.all_tasks {
            let task = arc.lock();
            if task.id == task_id {
                return Some(TaskInfo {
                    id: task.id,
                    name: task.name.clone(),
                    state: task.state,
                    priority: task.priority,
                    task_type: task.task_type,
                    entry_point: task.entry_point,
                });
            }
        }
        None
    }

    pub fn list_tasks(&self) -> Vec<TaskInfo> {
        self.all_tasks
            .iter()
            .map(|arc| {
                let task = arc.lock();
                TaskInfo {
                    id: task.id,
                    name: task.name.clone(),
                    state: task.state,
                    priority: task.priority,
                    task_type: task.task_type,
                    entry_point: task.entry_point,
                }
            })
            .collect()
    }
}

#[derive(Debug, Clone)]
pub struct TaskInfo {
    pub id: u64,
    pub name: alloc::string::String,
    pub state: TaskState,
    pub priority: TaskPriority,
    pub task_type: TaskType,
    pub entry_point: VirtAddr,
}

fn idle_task() -> ! {
    loop {
        unsafe { core::arch::asm!("hlt") };
    }
}
