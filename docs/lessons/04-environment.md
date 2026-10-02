# 04：搭建可复现的目标环境

本章回答：源码没有改动，为什么换一台电脑仍可能运行失败？先读第 03 章，使用 M1。先照[环境说明](../environment.md)准备 Linux/WSL2 工具，再在仓库根目录运行命令。

## 检查实际使用的工具

```sh
export PATH="$HOME/.cargo/bin:$PATH"
make doctor
rustc --version
rustup target list --installed
qemu-system-riscv64 --version
sha256sum bootloader/opensbi-riscv64.bin
```

Rust 应为 `1.85.0`，目标列表应包含 `riscv64gc-unknown-none-elf`。固件摘要应与环境表一致。记录自己的 QEMU 版本，不用 Windows 终端的 Rust 结果代替 Linux 结果。

工具链负责把源码编译成目标指令，链接器安排地址，objcopy 产生裸二进制，QEMU 装载固件和内核。任一层不匹配都可能导致失败。固定组合建立对照，之后改代码时才容易判断错误来自哪里。

## 用未修改参考代码建立对照

项目使用的 rCore 第一章提交为 `85fe952a04c4b671fef1beb2f470591ae7ea5123`，不是随时变化的分支 HEAD。下面的命令在已准备工具的 Linux 终端执行；从本仓库根目录开始。参考代码放到临时目录，不覆盖本项目。

```sh
PROJECT_ROOT="$PWD"
git clone --branch ch1 --single-branch https://github.com/rcore-os/rCore-Tutorial-v3.git /tmp/mini-os-rcore-ch1
git -C /tmp/mini-os-rcore-ch1 checkout 85fe952a04c4b671fef1beb2f470591ae7ea5123
cd /tmp/mini-os-rcore-ch1/os
RUSTFLAGS="-C link-arg=-Tsrc/linker-qemu.ld" cargo +1.85.0 build --release --config "$PROJECT_ROOT/.cargo/config.toml"
riscv64-linux-gnu-objcopy -O binary target/riscv64gc-unknown-none-elf/release/os /tmp/mini-os-reference.bin
qemu-system-riscv64 -machine virt -m 128M -smp 1 -nographic \
  -bios "$PROJECT_ROOT/bootloader/opensbi-riscv64.bin" \
  -device loader,file=/tmp/mini-os-reference.bin,addr=0x80200000
cd "$PROJECT_ROOT"
```

若临时目录已经存在，先确认它属于自己的旧实验，再改用新的目录名；不要强制覆盖。构建复用本项目的目标配置并明确指定上游已有的链接脚本，参考源码未修改。预期出现参考内核的 `Hello, world!` 及其段地址信息；它不会输出本项目的 T01 标记。项目保留[第一次参考日志](../demos/reference-ch1.log)与[第二次参考日志](../demos/reference-ch1-second.log)供对照。

## 源码路线与自己的运行

读[rust-toolchain.toml](../../rust-toolchain.toml) → [.cargo/config.toml](../../.cargo/config.toml) → [doctor.py](../../scripts/doctor.py) → [run.py](../../scripts/run.py)。随后执行 `make test CASE=T01`，确认自己的内核也启动。

## 小实验与口述

重开 Linux 终端，进入本仓库，再执行 `make doctor` 和 `make test CASE=T01`。若失败，记录第一条缺项，不同时更新全部工具。解释题：“为什么两次运行参考代码仍不等于自己完成内核？”参考口述：“参考运行建立工具环境的对照；自己的启动路径与日志需要另外检查。源码、目标、链接地址、固件和 QEMU 参数一起决定执行结果。”

[下一章：源码如何变成可执行文件](05-build-and-link.md) · [返回索引](../index.md)
