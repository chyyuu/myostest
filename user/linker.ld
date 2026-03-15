/* 用户程序链接脚本
 * 用户程序从虚拟地址 0x10000 开始加载 */
OUTPUT_ARCH(riscv)
ENTRY(_start)

BASE_ADDRESS = 0x10000;

SECTIONS
{
    . = BASE_ADDRESS;
    .text : {
        *(.text.entry)  /* 确保 _start 在最前面 */
        *(.text .text.*)
    }
    . = ALIGN(4096);
    .rodata : { *(.rodata .rodata.*) *(.srodata .srodata.*) }
    . = ALIGN(4096);
    .data : { *(.data .data.*) *(.sdata .sdata.*) }
    . = ALIGN(4096);
    sbss = .;
    .bss : { *(.bss .bss.*) *(.sbss .sbss.*) }
    ebss = .;
    /DISCARD/ : { *(.eh_frame) }
}
