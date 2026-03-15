//! 上下文切换汇编封装
use super::context::TaskContext;

core::arch::global_asm!(include_str!("switch.S"));

extern "C" {
    /// 执行任务上下文切换
    /// 保存当前任务上下文，加载下一个任务上下文
    pub fn __switch(current_task_cx_ptr: *mut TaskContext, next_task_cx_ptr: *const TaskContext);
}
