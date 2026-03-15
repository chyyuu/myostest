# 任务上下文切换汇编
#
# __switch(current_task_cx_ptr: *mut TaskContext, next_task_cx_ptr: *const TaskContext)
#
# 功能：保存当前任务的 callee-saved 寄存器到 current_task_cx_ptr 指向的内存，
#       然后从 next_task_cx_ptr 恢复下一个任务的 callee-saved 寄存器。
#
# 为什么只保存 callee-saved 寄存器？
# __switch 是一个普通函数调用，编译器会在调用点之前自动保存 caller-saved 寄存器。
# 根据 RISC-V 调用约定，被调用函数（__switch）有义务保存 callee-saved 寄存器（s0-s11, sp, ra）。
#
# TaskContext 内存布局（与 context.rs 中的结构体完全一致）：
# offset 0:  ra   (返回地址，任务恢复后跳转到哪里)
# offset 8:  sp   (栈指针，任务的内核栈位置)
# offset 16: s0   
# offset 24: s1   
# ...
# offset 104: s11

    .section .text
    .globl __switch
__switch:
    # a0 = current_task_cx_ptr（当前任务的上下文指针）
    # a1 = next_task_cx_ptr（下一个任务的上下文指针）

    # ---- 保存当前任务的寄存器 ----
    sd ra,  0(a0)       # 保存返回地址
    sd sp,  8(a0)       # 保存栈指针
    sd s0,  16(a0)      # 保存 callee-saved 寄存器 s0-s11
    sd s1,  24(a0)
    sd s2,  32(a0)
    sd s3,  40(a0)
    sd s4,  48(a0)
    sd s5,  56(a0)
    sd s6,  64(a0)
    sd s7,  72(a0)
    sd s8,  80(a0)
    sd s9,  88(a0)
    sd s10, 96(a0)
    sd s11, 104(a0)

    # ---- 恢复下一个任务的寄存器 ----
    ld ra,  0(a1)       # 恢复返回地址（将跳转到此地址继续执行）
    ld sp,  8(a1)       # 恢复栈指针（切换到下一个任务的内核栈）
    ld s0,  16(a1)
    ld s1,  24(a1)
    ld s2,  32(a1)
    ld s3,  40(a1)
    ld s4,  48(a1)
    ld s5,  56(a1)
    ld s6,  64(a1)
    ld s7,  72(a1)
    ld s8,  80(a1)
    ld s9,  88(a1)
    ld s10, 96(a1)
    ld s11, 104(a1)

    # ret 指令 = jalr x0, 0(ra)：跳转到 ra 保存的地址
    # 对于新任务：ra = trap_return，所以会进入 trap_return 函数，最终 sret 进入用户态
    # 对于恢复的任务：ra = 上次 __switch 的返回地址，继续之前的执行
    ret
