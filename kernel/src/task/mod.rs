//! 进程/任务管理子系统（T09 实现）
pub mod context;
pub mod manager;
pub mod processor;
pub mod task;
pub mod switch;

pub use context::TaskContext;
pub use processor::{
    current_task, current_trap_cx, current_user_token,
    run_tasks, schedule, take_current_task,
};
pub use manager::{add_task, fetch_task};
pub use task::{TaskControlBlock, TaskStatus};

use alloc::sync::Arc;

/// 让出当前 CPU 时间片（yield 系统调用）
pub fn suspend_current_and_run_next() {
    let task = take_current_task().unwrap();
    let mut task_inner = task.inner_exclusive_access();
    let task_cx_ptr = &mut task_inner.task_cx as *mut TaskContext;
    task_inner.task_status = TaskStatus::Ready;
    drop(task_inner);
    add_task(task);
    schedule(task_cx_ptr);
}

/// 当前任务退出
pub fn exit_current_and_run_next(exit_code: i32) {
    let task = take_current_task().unwrap();
    let mut inner = task.inner_exclusive_access();
    inner.task_status = TaskStatus::Zombie;
    inner.exit_code = exit_code;
    // 将子进程的父进程设置为 initproc
    {
        let mut initproc_inner = INITPROC.inner_exclusive_access();
        for child in inner.children.iter() {
            child.inner_exclusive_access().parent = Some(Arc::downgrade(&INITPROC));
            initproc_inner.children.push(child.clone());
        }
    }
    inner.children.clear();
    inner.memory_set.recycle_data_pages();
    drop(inner);
    drop(task);
    let mut _unused = TaskContext::zero_init();
    schedule(&mut _unused as *mut _);
}

use spin::Lazy;
use crate::fs::{open_file, OpenFlags};

/// initproc 全局实例（pid=0 的初始进程）
pub static INITPROC: Lazy<Arc<TaskControlBlock>> = Lazy::new(|| {
    // 从磁盘加载 initproc（就是 shell 程序）
    let inode = open_file("shell", OpenFlags::RDONLY)
        .expect("找不到 shell 程序！请确保已创建磁盘镜像");
    let v = inode.read_all();
    Arc::new(TaskControlBlock::new(&v))
});

/// 将 initproc 加入调度队列（内核启动完成后调用）
pub fn add_initproc() {
    add_task(INITPROC.clone());
}
