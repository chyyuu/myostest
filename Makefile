# ============================================================
# RISC-V 教学操作系统内核 - 顶层 Makefile
# 用法：
#   make build  - 编译内核和用户程序，生成 disk.img
#   make run    - 在 QEMU 中运行内核
#   make test   - 自动化测试（捕获输出验证）
#   make clean  - 清理所有构建产物
# ============================================================

# 工具链配置
QEMU         := qemu-system-riscv64
OBJCOPY      := rust-objcopy
OBJDUMP      := rust-objdump

# 编译模式：release 模式优化更好，debug 模式保留符号
MODE         ?= release
KERNEL_ELF   := kernel/target/riscv64gc-unknown-none-elf/$(MODE)/kernel
KERNEL_BIN   := kernel/target/riscv64gc-unknown-none-elf/$(MODE)/kernel.bin
DISK_IMG     := disk.img

# QEMU 启动参数
QEMU_ARGS := -machine virt \
             -nographic \
             -bios default \
             -kernel $(KERNEL_BIN) \
             -drive file=$(DISK_IMG),if=none,format=raw,id=x0 \
             -device virtio-blk-device,drive=x0,bus=virtio-mmio-bus.0

.PHONY: all build run test clean kernel user mkfs_tool disk

all: build

# ---- 构建目标 ------------------------------------------------
build: kernel disk
	@echo "[BUILD] 完成：$(KERNEL_BIN) + $(DISK_IMG)"

# 编译内核（release 模式）
kernel:
	@echo "[BUILD] 编译内核..."
	@cd kernel && cargo build --$(MODE) 2>&1
	@$(OBJCOPY) --strip-all -O binary $(KERNEL_ELF) $(KERNEL_BIN)
	@echo "[BUILD] 内核大小: $$(wc -c < $(KERNEL_BIN)) 字节"

# 编译用户程序
user:
	@echo "[BUILD] 编译用户程序..."
	@cd user && cargo build --$(MODE) 2>&1

# 编译 mkfs 工具（宿主机 x86_64）
mkfs_tool:
	@echo "[BUILD] 编译 mkfs 工具..."
	@cd mkfs && cargo build --release 2>&1

# 创建磁盘镜像（包含所有用户 ELF 文件）
disk: user mkfs_tool
	@echo "[BUILD] 创建磁盘镜像 $(DISK_IMG)..."
	@cargo run --manifest-path mkfs/Cargo.toml --release -- \
		$(DISK_IMG) \
		$$(find user/target/riscv64gc-unknown-none-elf/$(MODE) \
		   -maxdepth 1 -type f -executable 2>/dev/null | sort) \
		|| dd if=/dev/zero of=$(DISK_IMG) bs=1M count=32

# ---- 运行目标 ------------------------------------------------
run: build
	@echo "[RUN] 启动 QEMU..."
	$(QEMU) $(QEMU_ARGS)

# 调试模式（暂停等待 GDB 连接）
debug: build
	$(QEMU) $(QEMU_ARGS) -s -S

# ---- 测试目标 ------------------------------------------------
# 自动化测试：运行 QEMU 捕获输出，检查关键字
test: build
	@echo "[TEST] 运行自动化测试..."
	@timeout 60 $(QEMU) $(QEMU_ARGS) 2>&1 | tee /tmp/os_test_output.txt || true
	@echo "[TEST] 检查测试结果..."
	@grep -q "Hello, RISC-V OS!" /tmp/os_test_output.txt && echo "[PASS] 启动测试" || echo "[FAIL] 启动测试"
	@grep -q "Hello from userspace!" /tmp/os_test_output.txt && echo "[PASS] 用户程序测试" || echo "[FAIL] 用户程序测试"
	@grep -q "fork test passed" /tmp/os_test_output.txt && echo "[PASS] fork测试" || echo "[FAIL] fork测试"
	@grep -q "fs test passed" /tmp/os_test_output.txt && echo "[PASS] 文件系统测试" || echo "[FAIL] 文件系统测试"

# ---- 清理目标 ------------------------------------------------
clean:
	@echo "[CLEAN] 清理构建产物..."
	@cargo clean
	@rm -f $(DISK_IMG) $(KERNEL_BIN) /tmp/os_test_output.txt
	@echo "[CLEAN] 完成"
