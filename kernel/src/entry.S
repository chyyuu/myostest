# 内核汇编入口
#
# RISC-V 启动流程：
# 1. QEMU 加载 OpenSBI 到 0x80000000
# 2. OpenSBI 完成硬件初始化（时钟、串口等）
# 3. OpenSBI 跳转到内核入口 _start（地址 0x80200000）
# 4. _start 设置内核栈，跳转到 Rust 代码 rust_main
#
# 教学说明：
# - 汇编入口必须放在最开始（.text.entry 段），链接脚本保证它在 0x80200000
# - 内核需要一个初始栈才能执行任何 Rust 代码（函数调用需要栈）
# - 栈向下增长，所以 sp 初始化为栈的顶部地址（高地址端）

    .section .text.entry    # 声明这段代码属于 .text.entry 段
    .globl _start           # 让链接器和 OpenSBI 能找到入口符号
_start:
    # 初始化栈指针 sp 指向启动栈顶部
    # 启动栈定义在下方的 .bss.stack 段
    la sp, boot_stack_top
    
    # 跳转到 Rust 编写的内核主函数
    # call 指令会将返回地址保存在 ra 寄存器
    call rust_main

    # rust_main 不应该返回（它会调用 shutdown）
    # 如果意外返回，死循环防止随机执行
.Lhang:
    j .Lhang

# 启动栈（64 KB）
# 放在 .bss.stack 段，链接后在内核 BSS 段中
# 内核启动完成后，此栈只用于初始化阶段
    .section .bss.stack
    .globl boot_stack_bottom
boot_stack_bottom:
    .space 4096 * 16            # 64 KB 的启动栈空间
    .globl boot_stack_top
boot_stack_top:                 # 栈顶（高地址），sp 初始化指向这里
