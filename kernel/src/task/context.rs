//! 任务上下文（内核态上下文切换保存的寄存器）
//!
//! 当内核执行上下文切换时，需要保存当前任务的"执行现场"，
//! 以便之后能恢复继续执行。
//!
//! RISC-V 调用约定将寄存器分为两类：
//! - 调用者保存（caller-saved）：被调用函数可以随意覆盖（ra, t0-t6, a0-a7）
//! - 被调用者保存（callee-saved）：被调用函数必须保存并恢复（sp, s0-s11）
//!
//! 上下文切换是在 `__switch` 函数中发生的，它是一个"函数调用"，
//! 所以根据约定，`__switch` 必须保存所有 callee-saved 寄存器。
//! caller-saved 寄存器由编译器在调用 `__switch` 之前自动保存到栈上。

/// 内核态任务上下文
///
/// 布局必须与 switch.S 中的存取顺序完全一致！
#[repr(C)]
pub struct TaskContext {
    /// 返回地址（ra）：上下文恢复后跳转到哪里继续执行
    /// 新任务初始化为 `trap_return` 的地址（直接进入用户态）
    pub ra: usize,
    /// 栈指针（sp）：恢复时切换到对应任务的内核栈
    pub sp: usize,
    /// callee-saved 寄存器 s0-s11（共12个）
    pub s: [usize; 12],
}

impl TaskContext {
    /// 创建全零的任务上下文（用于 idle 任务）
    pub fn zero_init() -> Self {
        Self { ra: 0, sp: 0, s: [0; 12] }
    }

    /// 为新任务创建初始上下文
    ///
    /// 新任务第一次被调度时，会"返回"到 trap_return，
    /// 然后直接恢复用户态寄存器，进入用户程序执行。
    pub fn goto_trap_return(kstack_ptr: usize) -> Self {
        extern "C" { fn trap_return(); }
        Self {
            ra: trap_return as usize,
            sp: kstack_ptr,
            s: [0; 12],
        }
    }
}
