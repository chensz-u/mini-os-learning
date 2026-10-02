# mini-os-learning

使用 Rust，在 QEMU 的 RISC-V64 `virt` 机器中逐步制作小型教学操作系统。面向学过一点 C 和计算机组成、正在学习 Rust 的学生，配套中文讲解、源码阅读路线、动手实验和检查命令。

当前版本为 **M2：用户程序与任务调度**。保留 M1 的启动、静态检查、输出和受控 panic；加入用户 ELF 执行、write/exit/yield/getpid、错误码与地址区间检查、用户故障续行、协作轮转和 10 ms 模拟机时钟抢占。基础库提供安全的固定容量队列、十进制解析和整数地址范围检查。M2 使用最多 8 项的固定任务表与物理槽位，尚未启用 Sv39 地址空间隔离、进程创建、文件系统或用户命令行，浮点任务也不在当前支持范围内。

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
[boot] stack ready sp=0x80214f20 top=0x80215000
[boot] static init ok
RESULT T01 boot-ok
```

栈地址以该版本构建产物为准。`make test` 检查 T01—T07，保存 `tests/logs/` 和 `build/results.json`。T01—T06 以正常退出验收；T07 的 spin 持续运行，在观察到 peer 正常退出和至少三次定时事件后，由 runner 在 3 秒窗口结束时终止 QEMU，按 `observed-live` 验收。运行和调试请显式指定 CASE；无参数 `make run` 的默认值为预留的 `shell`，M2 尚没有交互命令行。

## 从哪里开始学

按[教程索引](docs/index.md)从第 00 章开始。想先观察成果，照 [M1 启动演示](docs/demos/m1-boot.md)与 [M2 用户任务演示](docs/demos/m2-tasks.md)运行，再读对应章节。L01—L08 提供基线、实际命令、观察问题、恢复步骤与参考解释，其中 L02/L03/L04/L07 配有 starter 与 solution 补丁。遇到报错，保留第一条关键错误，按[故障排查](docs/troubleshooting.md)定位。

| 目录 | 内容 |
| --- | --- |
| `os/` | 在 QEMU 里执行的内核 |
| `learning-core/` | 不依赖 `std` 的纯逻辑库及宿主测试 |
| `abi/`、`user/` | 共享调用约定、用户运行库与场景应用 |
| `bootloader/` | 已匹配的 OpenSBI 固件及授权记录 |
| `scripts/` | 在 Linux 宿主环境执行的构建、运行和检查脚本 |
| `tests/` | QEMU 场景断言和实际日志 |
| `docs/` | 教程、环境、排错和演示 |
| `labs/` | L01—L08 独立实验与参考解答 |

## 常用命令

均在仓库根目录的 Linux 终端执行。

| 命令 | 作用 |
| --- | --- |
| `make doctor` | 检查工具、目标和固件摘要 |
| `make build CASE=T01` | 生成 `build/kernel.elf` 和 `build/kernel.bin` |
| `make run CASE=T01` | 运行正常启动场景 |
| `make test CASE=T02` | 检查受控 panic 及正常完成标记缺席 |
| `make test CASE=T03` | 检查用户执行及退出码 |
| `make test CASE=T04` | 检查未知调用、越界与溢出错误返回 |
| `make test CASE=T05` | 检查用户非法指令、断点与批处理续行 |
| `make test CASE=T06` | 检查 yield 后交替输出顺序 |
| `make test CASE=T07` | 限时观察不 yield 的任务被抢占及 peer 进展 |
| `make test` | 运行本版本已实现的 QEMU 场景 |
| `make host-test` | 在 Linux 上检查纯逻辑库 |
| `make debug CASE=T01` | 暂停 QEMU，等待 GDB 连接 1234 端口 |

`make host-test` 通过只能说明基础库行为符合断言，内核与用户执行需要 `make test` 的独立证据。M1 快照为 `v0.1.0` / `lesson-00`—`lesson-07`，M2 快照为 `v0.2.0` / `lesson-08`—`lesson-13`；各里程碑的章节标签共用该里程碑最终源码。切换前保存个人修改，实验使用独立 worktree。M3 计划加入分页、进程、文件与用户命令行。实际发布记录见 [CHANGELOG](CHANGELOG.md)，存在的标签以 `git tag --list` 为准。

教材围绕本项目代码编写，机制参考 [rCore 官方教程](https://rcore-os.cn/rCore-Tutorial-Book-v3/)。平台与固件分别见 [QEMU `virt` 文档](https://www.qemu.org/docs/master/system/riscv/virt.html)和 [OpenSBI](https://github.com/riscv-software-src/opensbi)。源码许可为 [GPL-3.0](LICENSE)，固件及后续复用组件保留各自许可，详见[第三方来源](THIRD_PARTY.md)。
