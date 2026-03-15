//! 中断/异常处理子系统
//!
//! RISC-V 的中断/异常统称为"Trap"。
//! 当以下事件发生时，CPU 硬件自动将控制权转移给 trap handler：
//! - 异常（Exception）：指令执行错误（非法指令、页错误、ecall）
//! - 中断（Interrupt）：外部事件（时钟中断、外设中断）
//!
//! 关键 CSR（控制状态寄存器）：
//! - `stvec`：trap 入口地址（指向 __alltraps）
//! - `sstatus`：当前状态（SPP 位记录 trap 前的特权级）
//! - `scause`：trap 原因（最高位=1为中断，=0为异常）
//! - `stval`：附加信息（页错误时存放访问的虚拟地址）
//! - `sepc`：trap 时的 PC（sret 后恢复到此地址）
//! - `sscratch`：暂存寄存器（我们用来保存 TrapContext 地址）

pub mod context;
pub use context::TrapContext;

use crate::config::{TRAMPOLINE, TRAP_CONTEXT};
use crate::syscall::syscall;
use crate::task::{
    current_trap_cx, current_user_token, exit_current_and_run_next, suspend_current_and_run_next,
};
use crate::timer::set_next_trigger;
use riscv::register::{
    mtvec::TrapMode,
    scause::{self, Exception, Interrupt, Trap},
    sie, stval, stvec,
};

/// 嵌入 trap 汇编代码（__alltraps 和 __restore 函数）
core::arch::global_asm!(include_str!("trap.S"));

/// 初始化 trap 处理
///
/// 将 stvec 寄存器设置为 __alltraps 的地址，使用 Direct 模式
/// （所有 trap 都跳转到同一个入口地址，然后在 Rust 代码中分发）
pub fn init() {
    set_kernel_trap_entry();
}

/// 设置内核态 trap 入口
fn set_kernel_trap_entry() {
    unsafe {
        stvec::write(trap_from_kernel as usize, TrapMode::Direct);
    }
}

/// 设置用户态 trap 入口（指向 trampoline 中的 __alltraps）
pub fn set_user_trap_entry() {
    unsafe {
        // Trampoline 页的 __alltraps 函数位于 trampoline 基地址
        stvec::write(TRAMPOLINE, TrapMode::Direct);
    }
}

/// 开启时钟中断
///
/// 设置 sie.STIE 位（Supervisor Timer Interrupt Enable）
pub fn enable_timer_interrupt() {
    unsafe {
        sie::set_stimer();
    }
}

/// trap 处理主函数（由 __alltraps 中的 `jr t3` 跳转到此）
///
/// 注意：进入此函数时，CPU 已切换到内核页表和内核栈
#[no_mangle]
pub fn trap_handler() -> ! {
    // 在内核态期间，使用内核态 trap 入口（防止嵌套 trap 混乱）
    set_kernel_trap_entry();

    let cx = current_trap_cx();
    let scause = scause::read();
    let stval = stval::read();

    match scause.cause() {
        // 用户态 ecall：系统调用
        Trap::Exception(Exception::UserEnvCall) => {
            // sepc 指向 ecall 指令，系统调用返回后应跳过 ecall（+4 字节）
            cx.sepc += 4;
            // a7 = 系统调用号，a0-a2 = 参数
            // 返回值写入 a0
            let result = syscall(cx.x[17], [cx.x[10], cx.x[11], cx.x[12]]);
            // 注意：syscall 可能调用 exec，替换了地址空间，需要重新获取 cx
            let cx = current_trap_cx();
            cx.x[10] = result as usize;
        }
        // 存储页错误
        Trap::Exception(Exception::StoreFault)
        | Trap::Exception(Exception::StorePageFault) => {
            println!("[kernel] 存储页错误在 {:#x}，stval={:#x}，进程退出", cx.sepc, stval);
            exit_current_and_run_next(-2);
        }
        // 指令页错误
        Trap::Exception(Exception::InstructionFault)
        | Trap::Exception(Exception::InstructionPageFault) => {
            println!("[kernel] 指令页错误在 {:#x}，stval={:#x}，进程退出", cx.sepc, stval);
            exit_current_and_run_next(-2);
        }
        // 非法指令
        Trap::Exception(Exception::IllegalInstruction) => {
            println!("[kernel] 非法指令在 {:#x}，stval={:#x}，进程退出", cx.sepc, stval);
            exit_current_and_run_next(-3);
        }
        // 时钟中断：触发调度
        Trap::Interrupt(Interrupt::SupervisorTimer) => {
            set_next_trigger(); // 重新设置下次时钟中断
            suspend_current_and_run_next(); // 当前进程让出 CPU
        }
        // 其他未处理的 trap
        _ => {
            panic!(
                "未处理的 trap: cause={:?}, sepc={:#x}, stval={:#x}",
                scause.cause(), cx.sepc, stval
            );
        }
    }
    trap_return();
}

/// trap 处理完毕，返回用户态
///
/// 这个函数设置用户态 trap 入口，然后调用 __restore 切换回用户态。
#[no_mangle]
pub fn trap_return() -> ! {
    // 在返回用户态之前，将 stvec 改回指向 trampoline 中的 __alltraps
    set_user_trap_entry();

    let trap_cx_user_va = TRAP_CONTEXT;
    let user_satp = current_user_token();

    extern "C" {
        fn __alltraps();
        fn __restore();
    }

    // 计算 __restore 在 trampoline 页中的偏移量
    // 因为 __restore 在用户地址空间中的地址 = TRAMPOLINE + (__restore - __alltraps)
    let restore_va = __restore as usize - __alltraps as usize + TRAMPOLINE;

    unsafe {
        core::arch::asm!(
            "fence.i",      // 清空指令缓存（确保新页表映射的代码可访问）
            "jr {restore_va}",  // 跳转到 trampoline 中的 __restore
            restore_va = in(reg) restore_va,
            in("a0") trap_cx_user_va,  // 参数1：TrapContext 虚拟地址
            in("a1") user_satp,        // 参数2：用户页表 token
            options(noreturn)
        );
    }
}

/// 内核态 trap 处理（只处理内核中的 trap，通常是严重错误）
#[no_mangle]
pub fn trap_from_kernel() -> ! {
    panic!(
        "内核态 trap 发生！scause={:?}, stval={:#x}",
        scause::read().cause(),
        stval::read()
    );
}

/// 在 sstatus 中设置 SPP（用于 sret 的特权级控制）
pub use riscv::register::sstatus::SPP;
