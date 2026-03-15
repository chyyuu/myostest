# RISC-V 教学操作系统内核 — 开发过程文档

本文档记录操作系统内核的完整开发过程，供学习操作系统实现原理的学生参考。  
文档遵循"需求分析 → 规划 → 设计 → 实现 → 测试 → 问题修复 → 完成"的闭环流程。

---

## 1. 需求分析

**目标**：在 QEMU virt 机器（RISC-V 64 位）上，用 Rust 实现一个教学级操作系统内核，具备：

| 功能 | 说明 |
|------|------|
| 串口输出 | 通过 OpenSBI `console_putchar` ecall 打印字符 |
| 中断处理 | 时钟中断（调度）、系统调用、异常处理 |
| 内存管理 | Sv39 三级页表，物理帧分配器，内核堆 |
| virtio-blk 驱动 | 读写 QEMU 虚拟块设备（disk.img） |
| 文件系统 | SimpleFS：基于 virtio-blk 存储 ELF 用户程序 |
| 进程管理 | fork/exec/exit/waitpid，Round-Robin 调度 |
| 用户态 | 独立的用户地址空间、Trampoline 机制 |
| 测试用例 | hello/test_basic/test_process/test_fs 四个测试程序 |

---

## 2. 总体规划（11 个子任务）

将整个内核开发拆分为以下线性子任务，每完成一个子任务都要通过测试验证：

```
T01 工作空间初始化
T02 内核启动层（entry.S, SBI, console, panic）
T03 内存管理（Sv39 页表, 帧分配器, 内核堆）
T04 中断处理（alltraps/restore, 时钟中断）
T05 virtio-blk 驱动
T06 用户态库（_start, ecall, println!, 堆）
T07 用户测试程序（hello/test_basic/test_process/test_fs/shell）
T08 文件系统（SimpleFS, mkfs, OSInode, open/read）
T09 进程管理（TCB, fork/exec/exit/waitpid, 调度器）
T10 系统调用层集成（syscall 分发，连接 fs+task+mm）
T11 构建流水线（Makefile, disk.img, make test）
T12 文档（本文档 + 设计文档）
```

**任务顺序的必要性**：
- T01→T02：先有工具链才能写代码
- T02→T03：内核堆分配器需要串口输出调试；Sv39 页表需要链接脚本正确
- T03→T04：Trap 切换（__alltraps/restore）需要地址空间已初始化
- T04→T05：virtio DMA 需要能正确翻译物理地址，依赖 mm 完成
- T05→T08：文件系统在 virtio-blk 之上构建
- T06→T07：测试程序依赖用户库
- T08+T09→T10：系统调用层需要 fs、task、mm 全部就绪才能集成

---

## 3. 设计要点

### 3.1 地址空间布局

```
用户地址空间（Sv39，低地址）：
  0x10000 ..           ELF 代码/数据段
  user_stack_bottom .. user_stack_top   用户栈（8KB）
  TRAP_CONTEXT         TrapContext 页（保存 trap 上下文）
  TRAMPOLINE           Trampoline 页（__alltraps/__restore 汇编）

内核地址空间（Sv39，高低地址恒等映射 + 高地址内核栈）：
  0x80200000 .. ekernel  内核代码/数据/BSS（恒等映射）
  ekernel .. 0x88000000  物理帧池（恒等映射，供帧分配器管理）
  TRAMPOLINE             Trampoline 物理页（与用户共享同一物理帧）
  TRAMPOLINE - pid*(KERNEL_STACK_SIZE + GUARD_PAGE) .. top  各进程内核栈（帧映射）
```

### 3.2 Trap 处理流程

```
用户态 ecall / 时钟中断
    → __alltraps（TRAMPOLINE, 保存全部寄存器到 TRAP_CONTEXT）
    → 切换 satp = kernel_satp，sp = kernel_stack_top
    → trap_handler()（Rust, 分发系统调用/中断/异常）
    → trap_return()
    → __restore（TRAMPOLINE, 切换 satp = user_satp）
    → sret → 用户态
```

---

## 4. 实现与测试迭代（含 git 历史）

git log 记录了每个关键里程碑。每次提交都包含类型前缀说明发生了什么：

```
feat(Txx) = 功能实现
bug(Txx)  = 发现并记录 Bug
fix(Txx)  = 修复 Bug
test(Txx) = 测试验证
```

### T01 — 工作空间初始化
**commit**: `feat(T01): 初始化工作空间 - Cargo workspace、git、Makefile框架、rust-toolchain.toml`

建立三个 Cargo crate 组成的工作空间：
- `kernel`：RISC-V 内核（`no_std`, `no_main`，目标 `riscv64gc-unknown-none-elf`）
- `user`：用户程序和用户库（同一目标）
- `mkfs`：宿主机工具，生成 disk.img（`x86_64-unknown-linux-gnu`）

关键文件：`rust-toolchain.toml`（固定 `nightly-2024-05-02`）、`.gitignore`、`Makefile`。

---

### T02–T09 — 逐步实现各子系统

**commit**: `feat(T02): 内核启动层实现 - entry.S/SBI/console/panic/config及全部子系统骨架`

一次性实现了启动层（T02）到进程管理（T09）的所有骨架代码，包含：
- `entry.S`：从 SBI 跳入，设置内核栈，跳转到 `rust_main`
- `sbi.rs`：封装 `console_putchar`、`set_timer`、`shutdown` 等 SBI 调用
- `mm/`：Sv39 三级页表、帧分配器（RAII FrameTracker）、内核堆（buddy_system_allocator）
- `trap/`：__alltraps/__restore 汇编，时钟中断与调度
- `drivers/virtio_blk.rs`：基于 virtio-drivers 0.7.5 的 VirtIO 块设备驱动
- `fs/`：SimpleFS 文件系统（SuperBlock + Bitmap + Inode + 数据块）
- `task/`：任务控制块、Round-Robin 调度器、fork/exec/exit/waitpid

---

### T06–T07 — 用户态库与测试程序

**commit**: `feat(T06,T07): 用户态库和测试程序 - syscall封装/println!/panic/hello/test_basic/test_process/test_fs/shell`

- `user/src/lib.rs`：`_start` 入口、`init_heap`、`ecall` 封装、`println!` 宏
- `user/src/bin/hello.rs`：打印 "Hello from userspace!"
- `user/src/bin/test_basic.rs`：测试 `sys_getpid`、`sys_get_time`、`sys_yield`
- `user/src/bin/test_process.rs`：测试 `sys_fork`、`sys_waitpid`、`sys_exec`
- `user/src/bin/test_fs.rs`：测试 `sys_open`、`sys_read`、`sys_close`
- `user/src/bin/shell.rs`：交互式 Shell（fork+exec 模式）

---

### 首次 QEMU 测试（T02,T05,T08）

**commit**: `test(T02,T05,T08): QEMU验证 - 内核启动/virtio-blk/文件系统列目录均通过; task调度器待修复`

QEMU 测试验证了：
1. 内核正常启动，串口输出正常
2. virtio-blk 驱动可以读写 disk.img
3. SimpleFS 可以列出磁盘上的文件

**发现 Bug**：任务调度器中 `__switch` 上下文切换异常，待修复。

---

### Bug #1 — trap.S 寄存器加载顺序错误

**commit**: `bug(T09): trap.S中__alltraps的sp/t3加载顺序错误(先改sp后读t3→从内核栈偏移读取错误值)`

**现象**：进程切换后立即 panic 或跳转到错误地址。

**根本原因**：在 `__alltraps` 中，先把 `sp` 切换到内核栈（`ld sp, 35*8(sp)`），之后再读 `t3 = trap_handler` 地址时，用的已经是内核栈地址（旧 TrapContext 失效），读出的是内核栈上的垃圾数据。

**修复**：调整 `__alltraps` 中三行 `ld` 指令顺序：先读 `t2(kernel_satp)`、`t3(trap_handler)`，最后才把 `sp` 切换到内核栈。

---

### Bug #2 — VirtioHal::share 返回 VA 而非 PA

**commit**: `bug(T10): VirtioHal::share返回VA而非PA - 内核栈帧映射下VA≠PA,导致virtio设备访问错误物理地址`

**现象**：第一次读文件成功，但随机出现读取内容全为 0 的情况。

**根本原因**：`VirtioHal::share` 最初实现直接返回 VA（虚拟地址）作为 DMA 物理地址，对内核栈（帧映射，VA≠PA）完全错误。virtio 设备按错误物理地址写数据，内核读到的是零或随机值。

**修复**：在 `share` 中通过 `PageTable::from_token(kernel_token())` 软件查表，将 VA 翻译为真实 PA。

---

### Bug #3 — 用户程序非法指令（sstatus.FS 未启用 FPU）

**现象**：用户程序启动后立即触发 `IllegalInstruction` trap。

**根本原因**：`TrapContext::app_init_context` 中未初始化 `sstatus.FS` 字段，默认值为 0（Off），即 FPU 被禁止。Rust 编译器可能生成浮点相关指令（如 `memcpy` 的向量化优化），CPU 执行时触发非法指令异常。

**修复**：在 `app_init_context` 中加入 `sstatus::set_fs(FS::Initial)`，允许用户态使用 FPU。

---

### Bug #4 — SimpleFS 读取数据块 0 被误判为"未分配"

**commit**: `fix: ...` (含在 T10 集成提交中)

**现象**：`exec` 加载 ELF 时，`ELF magic` 打印全为 `00 00 00 00`。

**根本原因**：`read_at` 中用 `inode.direct[i] == 0` 判断"未分配块"。但 mkfs 从块编号 0 开始分配，第一个数据块编号正好是 0，导致读取提前中止。

**修复**：引入 `INVALID_BLOCK = u32::MAX` 作为哨兵值，同时在 mkfs 和内核中统一使用。

---

### Bug #5 — 用户程序第二次运行时触发非法指令（DMA 跨物理页边界）

**commit**: `fix: 修复 virtio DMA 跨物理页边界导致的数据损坏问题`

这是整个开发过程中**最复杂的 Bug**，调试耗时最长。

**现象**：
- 第一次 `exec test_basic`：通过
- 第二次 `exec test_basic`：在地址 `0x103cc`（init_heap 入口）处触发 `IllegalInstruction`，`stval=0x0`

**调试过程**：
1. 添加 exec 调试输出，发现两次 exec 的 `sstatus`、`entry`、`sp` 完全相同——排除 TrapContext 问题
2. 添加文本页物理帧内容验证，发现第二次运行时 `elf_data[0x1508]=0000`，即磁盘读取数据已损坏
3. 进一步确认：问题出现在 `read_all()` 返回时，部分 ELF 字节为零

**根本原因**：

`read_at` 在内核栈上分配 `block_buf: [u8; 4096]` 作为临时缓冲区。内核栈使用**帧映射**（Framed），4 个物理页不保证连续。该 4096 字节数组可能跨越物理页边界：

```
block_buf 在物理内存中分布（示例）：
  VA [A, A+3328) → 物理页 K2a（正确写入 DMA 数据）
  VA [A+3328, A+4096) → 物理页 K2b（未被 DMA 写入！）
```

每次 `read_blocks` 读一个 512 字节扇区，`VirtioHal::share` 返回扇区在**物理地址**处的起始 PA。virtio 设备从 PA 开始线性写 512 字节到物理内存。若扇区跨越物理页边界，设备写入的后半部分会落到 `K2a` 之后的物理地址（而不是 `K2b`），`K2b` 数据仍为 0。

**为什么第一次成功？**  
第一次运行时，帧分配器从 `current` 指针连续分配，得到的 `K1a` 和 `K1b` 在物理上相邻（PA 连续）。DMA 虽然跨了虚拟页边界，但因物理连续，实际写到了正确的物理位置。第二次运行后，物理帧来自 `recycled` 池，不保证物理相邻，DMA 数据丢失。

**修复**：

在 `read_block`/`write_block` 中，用 `frame_alloc()` 分配一个 4KB 恒等映射的物理页作为中间 DMA 缓冲区：

```rust
// 修复前：DMA 到内核栈（非连续物理页，可能跨界）
let mut block_buf = [0u8; BLOCK_SIZE];   // 栈分配，framed mapping
self.0.lock().read_blocks(start_sector + i, &mut block_buf[i*512..(i+1)*512]);

// 修复后：DMA 到物理页对齐的恒等映射缓冲区
let dma_frame = frame_alloc().expect("DMA 帧分配失败");
let dma_va = (dma_frame.ppn.0 << 12) as *mut u8;  // VA = PA（恒等映射）
self.0.lock().read_blocks(start_sector + i, sector_slice);   // sector_slice 在 dma_frame 内
buf.copy_from_slice(dma_buf);   // CPU 拷贝到目标（不经过 DMA）
```

恒等映射的帧：VA = PA，整个 4KB 在同一物理页内（page-aligned），不会跨物理页边界。

---

## 5. 测试验证

### 单元测试

每个子系统完成后通过 QEMU 验证：

```
make run   # 交互式运行，手动输入命令
```

### 自动化集成测试

```
make test  # 自动向 Shell 发送命令并检查输出
```

运行后输出：
```
  [PASS] 内核启动 + Shell 运行
  [PASS] hello: 用户程序基本运行
  [PASS] test_basic: 系统调用(getpid/time/yield)
  [PASS] test_process: fork/exec/waitpid
  [PASS] test_fs: 文件系统(open/read/close)
```

### git 提交历史

```
6afce6f fix: 修复 virtio DMA 跨物理页边界导致的数据损坏问题
061774e bug(T10): VirtioHal::share返回VA而非PA
5147ef6 bug(T09): trap.S中__alltraps的sp/t3加载顺序错误
cde824a test(T02,T05,T08): QEMU验证 - 内核启动/virtio-blk/文件系统均通过
99c3e6c feat(T06,T07): 用户态库和测试程序
6321700 feat(T02): 内核启动层实现
bf986ca feat(T01): 初始化工作空间
```

---

## 6. 经验总结（给学生的建议）

1. **小步迭代**：每次只实现一个最小功能单元，立即在 QEMU 上验证。切勿一次写完所有代码。

2. **DMA 地址翻译是陷阱**：设备驱动使用的是**物理地址**，而内核代码中的指针是**虚拟地址**。必须通过页表将 VA→PA，再传给设备。内核栈使用帧映射（VA≠PA），这一点常被遗漏。

3. **物理内存连续性**：帧分配器按需分配的物理页**不一定连续**。DMA 操作需要物理地址连续，若用非连续的缓冲区，数据可能写入错误位置。

4. **调试打印是最有效的工具**：在 `no_std` 裸机环境中，`println!` 是最重要的调试手段。添加详细的中间状态打印，比反复阅读代码更能快速定位问题。

5. **TLB 一致性**：修改页表后必须执行 `sfence.vma` 刷新 TLB，否则 CPU 继续使用旧的翻译结果。这是一类难以察觉的"成功时有效，失败时偶现"的 Bug。
