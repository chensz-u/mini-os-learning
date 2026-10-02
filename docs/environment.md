# M1 开发环境

## 哪个环境执行什么

Windows/VS Code 负责编辑，WSL2 提供 Linux 工具环境。Rust、Make、Python、QEMU 和 GDB 都在 Linux 终端执行；自己的内核只在 QEMU 模拟的 RISC-V 机器中执行。Windows 的 Rustlings 工具链与 WSL 的内核工具链分别管理。

推荐把仓库放在 Linux 的 `~/projects/mini-os-learning`，用 VS Code 的 WSL 窗口编辑。本文路径只作示例，不要求用户名相同。也支持在挂载目录下构建，但新版本复现优先使用 Linux 文件系统。

## 固定和已验证的组合

| 项目 | M1 基线 |
| --- | --- |
| 宿主 | WSL2，Ubuntu 20.04 |
| Rust | `1.85.0`，由根目录 `rust-toolchain.toml` 固定 |
| 目标 | `riscv64gc-unknown-none-elf` |
| QEMU | `qemu-system-riscv64` 4.2.1 |
| 宿主工具 | Python 3.8.10，GNU Make 4.2.1，GNU Binutils 2.34 |
| 目标机器 | `virt`，1 个 hart，128 MiB 内存 |
| 入口 | `0x80200000` |
| 固件 | Ubuntu `opensbi` 包的 `generic/fw_jump.bin`，随仓库保存为 `bootloader/opensbi-riscv64.bin` |
| 固件 SHA256 | `8f67ffcb51092ed53f36ea9ac5add1dd760774ba112596edf43f27627814ee86` |

其他 QEMU 版本先运行 T01/T02 再使用，不以版本更新推断兼容。固件调用使用 legacy SBI console/shutdown，与现代 SBI 扩展编号不同。不要只替换固件文件而保留不匹配的接口。[OpenSBI 官方说明](https://github.com/riscv-software-src/opensbi)解释固件提供的 SBI 服务；本项目使用的具体文件见[来源记录](../THIRD_PARTY.md)。

## 准备 Linux 工具

已有 WSL2 Ubuntu 时进入现有发行版。在 Windows PowerShell 中查看实际分发名称：

```powershell
wsl --list --verbose
wsl
```

进入 Linux 后执行以下命令；安装命令需要该发行版的管理员权限。

```sh
sudo apt-get update
sudo apt-get install -y build-essential python3 git curl qemu-system-misc binutils-riscv64-linux-gnu gdb-multiarch
```

已有 `rustup` 时不重复安装。在 Linux 中运行 `command -v rustup`；未安装时按 [Rust 官方安装页](https://www.rust-lang.org/tools/install)安装 Linux 工具链。然后在仓库根目录执行：

```sh
. "$HOME/.cargo/env"
export PATH="$HOME/.cargo/bin:$PATH"
rustup toolchain install 1.85.0 --profile minimal --component rustfmt --component clippy
rustup target add riscv64gc-unknown-none-elf --toolchain 1.85.0
make doctor
```

这两条 `rustup` 命令安装项目所需版本与目标，不改变全局默认版本。`doctor` 逐项输出工具版本、目标和固件摘要，全部符合时返回 0；缺项或版本/摘要不符时返回非零。检查在仓库根目录运行，避免读取其他项目的工具链配置。

## 重开终端后的复现

在新 Linux 终端进入仓库根目录，按同一顺序执行：

```sh
make doctor
make host-test
make build CASE=T01
make test
```

宿主测试验证纯逻辑；QEMU 测试验证内核实际执行。T01/T02 的完整输出分别写入 `tests/logs/T01.log` 和 `tests/logs/T02.log`。本版本执行 `make run CASE=T01` 后会关机返回终端，不会进入命令行。

## 实际启动命令

[运行脚本](../scripts/run.py)等价于下面的命令。在仓库根目录执行，并先构建内核：

```sh
qemu-system-riscv64 -machine virt -m 128M -smp 1 -nographic \
  -bios bootloader/opensbi-riscv64.bin \
  -device loader,file=build/kernel.bin,addr=0x80200000
```

`-bios` 选择固件，`loader` 将裸二进制装入与链接地址一致的位置。`-nographic` 把串口接到当前终端。QEMU 卡住时依次按 `Ctrl+A`、`X` 退出；这组按键是 QEMU 控制命令。[QEMU `virt` 官方文档](https://www.qemu.org/docs/master/system/riscv/virt.html)介绍模拟平台；当前文档可能描述比基线更新的功能，本文以实际脚本参数为准。
