/* 内核链接脚本：控制各段的虚拟地址和物理地址布局
 * QEMU virt 机器：OpenSBI 占用 0x80000000-0x801FFFFF
 * 内核从 0x80200000 开始加载 */
OUTPUT_ARCH(riscv)
ENTRY(_start)

BASE_ADDRESS = 0x80200000;

SECTIONS
{
    /* 内核加载地址 */
    . = BASE_ADDRESS;
    skernel = .;

    /* 代码段 */
    stext = .;
    .text : {
        /* 确保启动入口在最前面 */
        *(.text.entry)
        /* trampoline 代码（用于 trap 入口/出口，内核用户共享此页） */
        . = ALIGN(4096);
        strampoline = .;
        *(.text.trampoline)
        . = ALIGN(4096);
        *(.text .text.*)
    }
    . = ALIGN(4096);
    etext = .;

    /* 只读数据段（常量字符串等） */
    srodata = .;
    .rodata : {
        *(.rodata .rodata.*)
        *(.srodata .srodata.*)
    }
    . = ALIGN(4096);
    erodata = .;

    /* 读写数据段（已初始化全局变量） */
    sdata = .;
    .data : {
        *(.data .data.*)
        *(.sdata .sdata.*)
    }
    . = ALIGN(4096);
    edata = .;

    /* BSS 段（未初始化全局变量，运行前清零） */
    sbss = .;
    .bss : {
        *(.bss.stack)
        *(.bss .bss.*)
        *(.sbss .sbss.*)
    }
    . = ALIGN(4096);
    ebss = .;

    ekernel = .;

    /DISCARD/ : {
        *(.eh_frame)
    }
}
