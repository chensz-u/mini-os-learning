# 开发环境：Linux 工具与 QEMU 目标

当前描述 M3 `v0.3.0`；M1/M2 在其冻结标签中保留原环境说明。Windows/VS Code 负责编辑，Linux/WSL2 负责构建、打包与检查，内核只在 QEMU 模拟的 RISC-V 机器执行。Windows 的 Rustlings 工具链不需要改变。

## 固定与实测组合

| 项目 | 本地 M1—M3 实测 |
| --- | --- |
| 宿主 | WSL2，Ubuntu 20.04 |
| Rust | `1.85.0`，由根 `rust-toolchain.toml` 固定 |
| 目标 | `riscv64gc-unknown-none-elf` |
| QEMU | `qemu-system-riscv64` 4.2.1 |
| 宿主工具 | Python 3.8.10、GNU Make 4.2.1、GNU Binutils 2.34 |
| 目标机器 | `virt`，1 hart，128 MiB RAM |
| 内核入口 | `0x80200000` |
| 固件 | 随仓库的 `bootloader/opensbi-riscv64.bin`，日志 OpenSBI v0.9 |
| 固件 SHA256 | `8f67ffcb51092ed53f36ea9ac5add1dd760774ba112596edf43f27627814ee86` |
| 块设备 | legacy virtio-mmio，virtio-drivers 0.1.0，32 MiB 专用映像 |

实际工具记录见 [m3-environment.txt](demos/m3-environment.txt)。[GitHub CI](https://github.com/chensz-u/mini-os-learning/actions/runs/36999692362) 已在 Ubuntu 22.04、Rust 1.85.0、QEMU 6.2.0 下通过完整 M3 和历史 M1/M2 检查；[远端工具输出](demos/ci-environment.txt)单独记录。其他 QEMU 版本先运行完整测试，尤其 T11/T12，不从版本较新推断兼容。

固件调用使用 legacy SBI console/timer/shutdown，文件输入也用 legacy getchar；不直接替换成只支持其他扩展的固件。来源与许可见 [THIRD_PARTY](../THIRD_PARTY.md)，机制参考 [OpenSBI](https://github.com/riscv-software-src/opensbi)与 [QEMU virt](https://www.qemu.org/docs/master/system/riscv/virt.html)。

## 复用已有 WSL2 与准备 Linux 工具

在 Windows PowerShell 查看已有发行版：

```powershell
wsl --list --verbose
wsl
```

进入自己的 Ubuntu 后，在 Linux 终端安装缺少的工具：

```sh
sudo apt-get update
sudo apt-get install -y build-essential python3 git curl ripgrep qemu-system-misc binutils-riscv64-linux-gnu gdb-multiarch
```

已有 rustup 不重复安装；先 `command -v rustup`，缺少时按 [Rust 官方安装页](https://www.rust-lang.org/tools/install)安装 Linux 工具链。进入仓库根目录：

```sh
. "$HOME/.cargo/env"
export PATH="$HOME/.cargo/bin:$PATH"
rustup toolchain install 1.85.0 --profile minimal --component rustfmt --component clippy
rustup target add riscv64gc-unknown-none-elf --toolchain 1.85.0
cargo fetch --locked
make doctor
```

固定版本安装与项目文件共同选择版本，不改变 Windows 全局 Rust 或已有练习。推荐在 Linux 文件系统的 `~/projects/mini-os-learning` 建仓库并用 VS Code WSL 窗口编辑；挂载目录构建也已用于本地验证，但路径仅是示例。

doctor 要在仓库根运行，确认 Linux、工具版本、目标与固件摘要；缺项或固定值不符返回非零。准备命令需要 Linux 发行版的安装权限，不代表修改 Windows 的系统工具链。

## 从 PowerShell 调用现有 WSL

[windows.ps1](../scripts/windows.ps1)把 make 交给已有 WSL，并为该 Linux 用户选择其 Cargo bin。它不在 Windows 编译内核。如果只有一个 Ubuntu 发行版、默认 Linux 用户已装好工具，仓库根执行：

```powershell
.\scripts\windows.ps1 -Action doctor
.\scripts\windows.ps1 -Action run
.\scripts\windows.ps1 -Action test -Case T09
```

多发行版或不同 Linux 用户时显式传 `-Distro`、`-LinuxUser`。例如只有在真实发行版叫 Ubuntu、工具装在 student 用户下时，使用：

```powershell
.\scripts\windows.ps1 -Action run -Distro Ubuntu -LinuxUser student
```

按 `wsl --list --verbose` 和 Linux `whoami` 替换示例值；工具必须装在实际所选用户下。缺少组件时先回 Linux 补齐，不改成使用 Windows Cargo 或 Visual Studio。

## 重开终端后的检查与运行

```sh
make doctor
make fmt
make host-test
make docs
make test
make run
```

host-test 包含核心 42 项、文件层 4 项 Rust 测试，以及 3 项 runner 子进程回归；QEMU 的 T01—T12/P01 独立验证机器执行。test 保存对应日志与 `build/results.json`；单 CASE 的结果仅涵盖该项。T02 是受控 panic，T07 是 observed-live，其余按正常完成判定。

默认 run 是 M3 用户 shell，第一次缺少 fs.img 时创建，已有保留。build 只更新 ELF/bin，不生成或覆盖映像。单独创建用 `make fs-image`，已有拒绝；明确要清空重建才使用 `make fs-image FORCE=1`。测试专用 test-T11/test-T12 映像与手动 fs.img 分开。

## QEMU 参数与调试

M3 shell 运行脚本在构建和准备映像后使用以下参数：

```sh
qemu-system-riscv64 -machine virt -m 128M -smp 1 -nographic \
  -bios bootloader/opensbi-riscv64.bin \
  -device loader,file=build/kernel.bin,addr=0x80200000 \
  -global virtio-mmio.force-legacy=true \
  -drive file=build/fs.img,if=none,format=raw,id=disk0,cache=writethrough \
  -device virtio-blk-device,drive=disk0
```

无文件系统 CASE 不加磁盘参数；实际选择见 [run.py](../scripts/run.py)。`-nographic` 将串口接到终端，看到 `mini-os>` 后输入用户命令。正常结束用 shell shutdown；卡住用 `Ctrl+a` 后 `x` 退出，不把强制退出记为持久性验收。

`make debug CASE=T08` 加 `-S -s`，在另一终端用 `gdb-multiarch build/kernel.elf -ex 'target remote :1234'` 连接。调试与完整复现见[第 21 章](lessons/21-reproduce-and-debug.md)。
