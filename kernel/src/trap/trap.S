# Trap 入口/出口汇编代码
#
# 这段代码放在 Trampoline 页（虚拟地址最高处），在内核和用户地址空间中都映射到同一个物理页。
# 这样在切换页表的前后，这段代码都是可访问的。
#
# TrapContext 布局（与 context.rs 完全对应）：
# 偏移 0*8 ~ 31*8: x0 ~ x31（通用寄存器）
# 偏移 32*8: sstatus
# 偏移 33*8: sepc
# 偏移 34*8: kernel_satp
# 偏移 35*8: kernel_sp
# 偏移 36*8: trap_handler

    .section .text.trampoline
    .globl __alltraps
    .globl __restore
    .align 2    # 对齐到 4 字节（stvec 要求地址 4 字节对齐）

# __alltraps: 保存用户态寄存器，切换到内核态
# 进入时：
#   - sscratch 中保存着 TrapContext 的虚拟地址（在用户地址空间）
#   - CPU 已经切换到 S 模式，但 satp 还是用户页表
__alltraps:
    # 交换 sp 和 sscratch：
    # 之后 sp = TrapContext 地址，sscratch = 用户栈指针
    csrrw sp, sscratch, sp
    
    # 保存除 sp 之外的所有通用寄存器到 TrapContext
    # sp 现在指向 TrapContext（位于用户地址空间的固定位置）
    sd x1,   1*8(sp)    # ra
    # x2 = sp，需要特殊处理，暂时跳过
    sd x3,   3*8(sp)    # gp
    sd x4,   4*8(sp)    # tp
    sd x5,   5*8(sp)    # t0
    sd x6,   6*8(sp)    # t1
    sd x7,   7*8(sp)    # t2
    sd x8,   8*8(sp)    # s0/fp
    sd x9,   9*8(sp)    # s1
    sd x10, 10*8(sp)    # a0
    sd x11, 11*8(sp)    # a1
    sd x12, 12*8(sp)    # a2
    sd x13, 13*8(sp)    # a3
    sd x14, 14*8(sp)    # a4
    sd x15, 15*8(sp)    # a5
    sd x16, 16*8(sp)    # a6
    sd x17, 17*8(sp)    # a7（系统调用号）
    sd x18, 18*8(sp)    # s2
    sd x19, 19*8(sp)    # s3
    sd x20, 20*8(sp)    # s4
    sd x21, 21*8(sp)    # s5
    sd x22, 22*8(sp)    # s6
    sd x23, 23*8(sp)    # s7
    sd x24, 24*8(sp)    # s8
    sd x25, 25*8(sp)    # s9
    sd x26, 26*8(sp)    # s10
    sd x27, 27*8(sp)    # s11
    sd x28, 28*8(sp)    # t3
    sd x29, 29*8(sp)    # t4
    sd x30, 30*8(sp)    # t5
    sd x31, 31*8(sp)    # t6

    # 读取用户栈指针（在 csrrw 时被保存到 sscratch）
    # 并保存到 TrapContext.x[2]
    csrr t0, sscratch
    sd t0, 2*8(sp)      # 保存用户 sp

    # 保存 sstatus 和 sepc
    csrr t0, sstatus
    csrr t1, sepc
    sd t0, 32*8(sp)     # TrapContext.sstatus
    sd t1, 33*8(sp)     # TrapContext.sepc

    # 从 TrapContext 读取内核页表、内核栈和 trap_handler 地址
    # 关键：必须在修改 sp 之前读取 trap_handler 和 kernel_satp！
    # 因为这三个字段都通过 sp（TrapContext基址）寻址
    ld t2, 34*8(sp)     # kernel_satp（内核页表，TrapContext[34]）
    ld t3, 36*8(sp)     # trap_handler 地址（TrapContext[36]）
    ld sp, 35*8(sp)     # kernel_sp（切换到内核栈，TrapContext[35]，最后修改sp）
    # 此处 sp 已指向内核栈，后续不能再通过 sp 访问 TrapContext

    # 切换到内核页表
    # satp 格式：[63:60]=8（Sv39），[43:0]=根页表物理页号
    csrw satp, t2
    sfence.vma          # 刷新 TLB，使新页表立即生效

    # 跳转到 trap_handler（Rust 函数）
    # t3 = trap_handler 的地址（已在上面加载）
    jr t3

# __restore: 从内核态恢复到用户态
# 参数：a0 = TrapContext 的物理地址（或用户地址空间中的虚拟地址）
#       a1 = 用户页表 token（satp 值）
__restore:
    # 切换回用户页表
    csrw satp, a1
    sfence.vma

    # 将 TrapContext 地址保存到 sscratch（下次 trap 时会用到）
    csrw sscratch, a0

    # 用 a0 作为 TrapContext 指针
    mv sp, a0

    # 恢复 sstatus 和 sepc
    ld t0, 32*8(sp)
    ld t1, 33*8(sp)
    csrw sstatus, t0
    csrw sepc, t1

    # 恢复所有通用寄存器（除 sp 外）
    ld x1,  1*8(sp)
    ld x3,  3*8(sp)
    ld x4,  4*8(sp)
    ld x5,  5*8(sp)
    ld x6,  6*8(sp)
    ld x7,  7*8(sp)
    ld x8,  8*8(sp)
    ld x9,  9*8(sp)
    ld x10, 10*8(sp)
    ld x11, 11*8(sp)
    ld x12, 12*8(sp)
    ld x13, 13*8(sp)
    ld x14, 14*8(sp)
    ld x15, 15*8(sp)
    ld x16, 16*8(sp)
    ld x17, 17*8(sp)
    ld x18, 18*8(sp)
    ld x19, 19*8(sp)
    ld x20, 20*8(sp)
    ld x21, 21*8(sp)
    ld x22, 22*8(sp)
    ld x23, 23*8(sp)
    ld x24, 24*8(sp)
    ld x25, 25*8(sp)
    ld x26, 26*8(sp)
    ld x27, 27*8(sp)
    ld x28, 28*8(sp)
    ld x29, 29*8(sp)
    ld x30, 30*8(sp)
    ld x31, 31*8(sp)

    # 最后恢复 sp（用户栈指针），此时不再能访问 TrapContext
    ld sp, 2*8(sp)

    # sret: 返回到用户态
    # - 根据 sstatus.SPP 决定返回 U/S 模式（我们设置为 U）
    # - PC 恢复为 sepc 中保存的值（系统调用的下一条指令）
    sret
