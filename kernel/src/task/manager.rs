//! 任务管理器（就绪队列）
use super::task::TaskControlBlock;
use alloc::collections::VecDeque;
use alloc::sync::Arc;
use spin::{Lazy, Mutex};

/// 全局就绪队列
pub static TASK_MANAGER: Lazy<Mutex<TaskManager>> = Lazy::new(|| {
    Mutex::new(TaskManager::new())
});

pub struct TaskManager {
    ready_queue: VecDeque<Arc<TaskControlBlock>>,
}

impl TaskManager {
    pub fn new() -> Self { Self { ready_queue: VecDeque::new() } }
    pub fn add(&mut self, task: Arc<TaskControlBlock>) { self.ready_queue.push_back(task); }
    pub fn fetch(&mut self) -> Option<Arc<TaskControlBlock>> { self.ready_queue.pop_front() }
}

/// 将任务加入就绪队列
pub fn add_task(task: Arc<TaskControlBlock>) { TASK_MANAGER.lock().add(task); }

/// 从就绪队列取出任务
pub fn fetch_task() -> Option<Arc<TaskControlBlock>> { TASK_MANAGER.lock().fetch() }
