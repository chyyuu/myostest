//! 标准输入/输出文件实现
use super::File;
use crate::mm::UserBuffer;
use crate::sbi::{console_putchar, console_getchar};

/// 标准输入（fd=0）：从 SBI 串口读字符
pub struct Stdin;

/// 标准输出（fd=1）：通过 SBI 串口写字符
pub struct Stdout;

impl File for Stdin {
    fn readable(&self) -> bool { true }
    fn writable(&self) -> bool { false }

    fn read(&self, mut buf: UserBuffer) -> usize {
        // 阻塞等待，直到读到一个字符
        assert_eq!(buf.len(), 1, "Stdin 每次只读一个字符");
        let mut c: usize;
        loop {
            c = console_getchar();
            if c == 0 || c == usize::MAX {
                // 没有字符，让出 CPU
                crate::task::suspend_current_and_run_next();
                continue;
            }
            break;
        }
        let ch = c as u8;
        unsafe { buf.buffers[0].as_mut_ptr().write_volatile(ch) };
        1
    }

    fn write(&self, _buf: UserBuffer) -> usize { panic!("不能写 Stdin") }
}

impl File for Stdout {
    fn readable(&self) -> bool { false }
    fn writable(&self) -> bool { true }

    fn read(&self, _buf: UserBuffer) -> usize { panic!("不能读 Stdout") }

    fn write(&self, buf: UserBuffer) -> usize {
        for slice in buf.buffers.iter() {
            for &byte in slice.iter() {
                console_putchar(byte as usize);
            }
        }
        buf.len()
    }
}
