# mini-os-learning

使用 Rust，在 QEMU 的 RISC-V64 `virt` 机器中逐步制作小型教学操作系统。面向学过一点 C 和计算机组成、正在学习 Rust 的学生，配套中文讲解、源码阅读路线、动手实验和检查命令。

当前版本为 **M1：能启动的小内核**。内核准备启动栈、初始化静态数据，通过 SBI 输出日志，并在正常结束或受控 panic 后关闭模拟器。基础库提供安全的固定容量队列、十进制解析和整数地址范围检查。用户程序、任务调度、分页、进程、文件系统和命令行仍是后续阶段计划。

## 快速开始

在 Linux 或 WSL2 的 Linux 终端中执行；下列命令的工作目录是仓库根目录。首次准备工具请先读[环境说明](docs/environment.md)。项目固定 Rust `1.85.0`，目标为 `riscv64gc-unknown-none-elf`。

```sh
git clone https://github.com/chensz-u/mini-os-learning.git
cd mini-os-learning
make doctor
make host-test
make run CASE=T01
make test
```

私有仓库需要拥有访问权限。`make run CASE=T01` 在固件信息后显示自己的内核日志，随后返回 Linux 提示符：

```text
[boot] mini-os-learning case=T01
[boot] stack ready top=0x80215000
[boot] static init ok
RESULT T01 boot-ok
```

栈地址以该版本构建产物为准。`make test` 依次检查当前已实现的 T01 正常启动、T02 受控 panic，保存 `tests/logs/` 日志和 `build/results.json`。M1 请显式使用 `CASE=T01` 运行和调试；无参数 `make run` 的默认值为预留的 `shell`，本版本没有交互命令行。

## 从哪里开始学

按[教程索引](docs/index.md)从第 00 章开始。想先观察成果，照[五分钟 M1 演示](docs/demos/m1-boot.md)运行，再读第 05—07 章解释启动过程。遇到报错，保留第一条关键错误，按[故障排查](docs/troubleshooting.md)定位。

| 目录 | 内容 |
| --- | --- |
| `os/` | 在 QEMU 里执行的内核 |
| `learning-core/` | 不依赖 `std` 的纯逻辑库及宿主测试 |
| `bootloader/` | 已匹配的 OpenSBI 固件及授权记录 |
| `scripts/` | 在 Linux 宿主环境执行的构建、运行和检查脚本 |
| `tests/` | QEMU 场景断言和实际日志 |
| `docs/` | 教程、环境、排错和演示 |

## 常用命令

均在仓库根目录的 Linux 终端执行。

| 命令 | 作用 |
| --- | --- |
| `make doctor` | 检查工具、目标和固件摘要 |
| `make build CASE=T01` | 生成 `build/kernel.elf` 和 `build/kernel.bin` |
| `make run CASE=T01` | 运行正常启动场景 |
| `make test CASE=T02` | 检查受控 panic 及正常完成标记缺席 |
| `make test` | 运行本版本已实现的 QEMU 场景 |
| `make host-test` | 在 Linux 上检查纯逻辑库 |
| `make debug CASE=T01` | 暂停 QEMU，等待 GDB 连接 1234 端口 |

`make host-test` 通过只能说明基础库行为符合断言，内核启动需要 `make test` 的独立证据。M2 计划加入用户态、系统调用和调度；M3 计划加入分页、进程、文件与用户命令行。里程碑采用 `v0.1.0`、`v0.2.0`、`v0.3.0`，实际发布情况见[变更记录](CHANGELOG.md)，已存在标签以 `git tag --list` 为准。

教材围绕本项目代码编写，机制参考 [rCore 官方教程](https://rcore-os.cn/rCore-Tutorial-Book-v3/)。平台与固件分别见 [QEMU `virt` 文档](https://www.qemu.org/docs/master/system/riscv/virt.html)和 [OpenSBI](https://github.com/riscv-software-src/opensbi)。源码许可为 [GPL-3.0](LICENSE)，固件及后续复用组件保留各自许可，详见[第三方来源](THIRD_PARTY.md)。
