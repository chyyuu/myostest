# ============================================================
# RISC-V 教学操作系统内核 - 顶层 Makefile
# ============================================================

# 工具配置
QEMU         := qemu-system-riscv64
OBJCOPY      := rust-objcopy

# 编译模式
MODE         ?= release
TARGET       := riscv64gc-unknown-none-elf
TARGET_DIR   := /home/chyyuu/myostest/target

# 路径
KERNEL_ELF   := $(TARGET_DIR)/$(TARGET)/$(MODE)/kernel
KERNEL_BIN   := $(TARGET_DIR)/$(TARGET)/$(MODE)/kernel.bin
DISK_IMG     := disk.img
MKFS         := $(TARGET_DIR)/$(MODE)/mkfs

# 用户程序列表
USER_BINS := $(addprefix $(TARGET_DIR)/$(TARGET)/$(MODE)/, \
    hello shell test_basic test_process test_fs)
USER_BINS_STRIPPED := $(addsuffix _stripped, $(USER_BINS))

# QEMU 启动参数
QEMU_ARGS := -machine virt \
             -nographic \
             -bios default \
             -kernel $(KERNEL_BIN) \
             -drive file=$(DISK_IMG),if=none,format=raw,id=x0 \
             -device virtio-blk-device,drive=x0,bus=virtio-mmio-bus.0 \
             -m 128M

.PHONY: all build run test clean kernel user mkfs_tool disk

all: build

# ---- 构建目标 ------------------------------------------------
build: kernel disk
	@echo "[BUILD] 完成: $(KERNEL_BIN) + $(DISK_IMG)"

# 编译内核
kernel:
	@echo "[BUILD] 编译内核..."
	@cd kernel && CARGO_TARGET_DIR=$(TARGET_DIR) cargo build --$(MODE) 2>&1
	@$(OBJCOPY) --strip-all -O binary $(KERNEL_ELF) $(KERNEL_BIN)
	@echo "[BUILD] 内核大小: $$(wc -c < $(KERNEL_BIN)) 字节"

# 编译用户程序
user:
	@echo "[BUILD] 编译用户程序..."
	@cd user && CARGO_TARGET_DIR=$(TARGET_DIR) cargo build --$(MODE) 2>&1
	@echo "[BUILD] 剥离符号..."
	@for f in $(USER_BINS); do \
		$(OBJCOPY) --strip-all $$f $${f}_stripped 2>/dev/null || cp $$f $${f}_stripped; \
	done

# 编译 mkfs 工具（宿主机）
mkfs_tool:
	@echo "[BUILD] 编译 mkfs..."
	@CARGO_TARGET_DIR=$(TARGET_DIR) cargo build --release -p mkfs --manifest-path mkfs/Cargo.toml 2>&1
	@echo "[BUILD] mkfs 编译完成"

# 创建磁盘镜像
disk: user mkfs_tool
	@echo "[BUILD] 创建磁盘镜像 $(DISK_IMG)..."
	@$(MKFS) $(DISK_IMG) $(USER_BINS_STRIPPED)
	@echo "[BUILD] 磁盘镜像大小: $$(wc -c < $(DISK_IMG)) 字节"

# ---- 运行目标 ------------------------------------------------
run: build
	@echo "[RUN] 启动 QEMU..."
	@echo "[RUN] 退出: 按 Ctrl+A 然后 X"
	$(QEMU) $(QEMU_ARGS)

# GDB 调试模式
debug: build
	@echo "[DEBUG] QEMU 等待 GDB 连接 localhost:1234..."
	$(QEMU) $(QEMU_ARGS) -s -S &
	@sleep 1
	@riscv64-unknown-elf-gdb $(KERNEL_ELF) \
		-ex 'target remote localhost:1234' \
		-ex 'break rust_main' \
		-ex 'continue'

# ---- 测试目标 ------------------------------------------------
# 自动化测试：向 QEMU Shell 依次发送各测试程序命令，收集输出后检查通过情况
test: build
	@echo "[TEST] 启动自动化集成测试..."
	@echo "[TEST] 依次运行：hello、test_basic、test_process、test_fs"
	@( \
		sleep 4;       echo "hello"; \
		sleep 6;       echo "test_basic"; \
		sleep 14;      echo "test_process"; \
		sleep 22;      echo "test_fs"; \
		sleep 14;      echo ""; \
	) | timeout 65 $(QEMU) $(QEMU_ARGS) 2>&1 | tee /tmp/os_test_output.txt || true
	@echo ""
	@echo "======================================"
	@echo "  自动化测试结果汇总"
	@echo "======================================"
	@PASS=0; FAIL=0; \
	check() { \
		if grep -q "$$1" /tmp/os_test_output.txt; then \
			echo "  [PASS] $$2"; PASS=$$((PASS+1)); \
		else \
			echo "  [FAIL] $$2"; FAIL=$$((FAIL+1)); \
		fi; \
	}; \
	grep -q "RISC-V 教学操作系统 Shell" /tmp/os_test_output.txt \
		&& echo "  [PASS] 内核启动 + Shell 运行" || echo "  [FAIL] 内核启动"; \
	grep -q "Hello from userspace" /tmp/os_test_output.txt \
		&& echo "  [PASS] hello: 用户程序基本运行" || echo "  [FAIL] hello: 用户程序"; \
	grep -q "基础系统调用测试全部通过" /tmp/os_test_output.txt \
		&& echo "  [PASS] test_basic: 系统调用(getpid/time/yield)" || echo "  [FAIL] test_basic"; \
	grep -q "fork test passed" /tmp/os_test_output.txt \
		&& echo "  [PASS] test_process: fork/exec/waitpid" || echo "  [FAIL] test_process"; \
	grep -q "fs test passed" /tmp/os_test_output.txt \
		&& echo "  [PASS] test_fs: 文件系统(open/read/close)" || echo "  [FAIL] test_fs"; \
	echo "======================================"

# ---- 清理目标 ------------------------------------------------
clean:
	@echo "[CLEAN] 清理构建产物..."
	@CARGO_TARGET_DIR=$(TARGET_DIR) cargo clean 2>/dev/null || true
	@rm -f $(DISK_IMG) $(KERNEL_BIN) /tmp/os_test_output.txt
	@echo "[CLEAN] 完成"
