//! Trap 上下文（TrapContext）
//!
//! 当 CPU 从用户态陷入内核态时，需要保存用户态的所有寄存器状态，
//! 以便 trap 处理完毕后能够完整恢复用户程序的执行。
//!
//! TrapContext 存储在用户地址空间的 TRAP_CONTEXT 虚拟地址处（固定位置）。
//! 这样内核可以通过访问这个固定地址读写 TrapContext，无需知道进程的具体地址布局。
//!
//! 布局必须与 trap.S 中的 `sd`/`ld` 指令偏移量完全一致！

use riscv::register::sstatus::{self, FS, SPP};

/// 保存用户态所有寄存器的结构体
///
/// 在 trap.S 的 `__alltraps` 中，使用硬编码的偏移量将寄存器存入此结构体，
/// 因此字段顺序和偏移量极为关键，不能随意修改。
#[repr(C)]
pub struct TrapContext {
    /// 32 个通用寄存器（x0-x31）
    /// x0 = zero（恒为 0，但为了偏移量对齐仍留位置）
    /// x1 = ra（返回地址）
    /// x2 = sp（用户栈指针）
    /// x10-x17 = a0-a7（函数参数/系统调用参数）
    pub x: [usize; 32],
    /// sstatus 寄存器：保存 SPP 位（表示 trap 前是用户态/内核态）
    /// sret 时会根据 SPP 恢复到对应模式
    pub sstatus: usize,
    /// sepc 寄存器：保存触发 trap 时的程序计数器
    /// 对于系统调用，需要手动加 4（指向 ecall 的下一条指令）
    pub sepc: usize,
    /// 内核页表（satp 值）：在 trap 入口时切换到内核地址空间
    pub kernel_satp: usize,
    /// 内核栈指针：切换到内核后使用的栈
    pub kernel_sp: usize,
    /// trap_handler 函数地址：trap.S 中调用此函数处理具体的 trap
    pub trap_handler: usize,
}

impl TrapContext {
    /// 初始化用户程序的 TrapContext
    ///
    /// 第一次"返回"用户态时使用此上下文，相当于模拟一次 trap 返回。
    ///
    /// # 参数
    /// - `entry`: 用户程序入口地址（ELF 的 entry point）
    /// - `sp`: 用户栈顶地址
    /// - `kernel_satp`: 内核页表 token
    /// - `kernel_sp`: 内核栈顶地址
    /// - `trap_handler`: `trap_handler` 函数的地址
    pub fn app_init_context(
        entry: usize,
        sp: usize,
        kernel_satp: usize,
        kernel_sp: usize,
        trap_handler: usize,
    ) -> Self {
        // 设置 SPP = User（sret 后进入用户模式）
        unsafe { sstatus::set_spp(SPP::User); }
        // 设置 FS = Initial，允许用户态浮点指令（FS=Off 会导致非法指令异常）
        // 即使用户程序不显式使用浮点，Rust 编译器也可能生成浮点指令（如 memcpy）
        unsafe { sstatus::set_fs(FS::Initial); }
        let sstatus_val = sstatus::read();
        // 将 sstatus 的内部位值提取出来
        let sstatus_bits = unsafe {
            core::mem::transmute::<_, usize>(sstatus_val)
        };
        let mut cx = Self {
            x: [0; 32],
            sstatus: sstatus_bits,
            sepc: entry,       // sret 后跳转到用户程序入口
            kernel_satp,
            kernel_sp,
            trap_handler,
        };
        cx.set_sp(sp); // 设置用户栈指针（x2 = sp）
        cx
    }

    /// 设置栈指针（x2 = sp）
    pub fn set_sp(&mut self, sp: usize) { self.x[2] = sp; }
}
