# MiniOS

```text
 __  __ _       _  ___  ____
|  \/  (_)_ __ (_)/ _ \/ ___|
| |\/| | | '_ \| | | | \___ \
| |  | | | | | | | |_| |___) |
|_|  |_|_|_| |_|_|\___/|____/
```

**MiniOS** 是一个面向 64 位 RISC-V（单核 QEMU `virt`）的 Rust 教学型操作系统与双内核实验平台，配套 22 章中文教材与 22 项递进实验。

仓库在同一套用户态 ABI、用户程序和共享文件系统之上维护两套可独立运行的内核：**原教学内核**（`os/`，从裸机启动、页表与进程逐步构建）与 **ArceOS 迁移版**（`migration/arceos/`，基于固定版本 ArceOS v0.2.0 底座，实现 COW、按需堆、私有/共享内存映射、匿名共享通信、限时等待与 2 MiB 日志盘断电恢复）。

## 阶段与实验内容

| 阶段 | 核心机制 | 教材与设计文档 | 对应实验 | 验收入口 |
| --- | --- | --- | --- | --- |
| 阶段 1 · 启动与异常（M1） | 裸机入口、链接脚本、SBI 控制台、受控 panic | [00–07 章](docs/index.md) · [M1 演示](docs/demos/m1-boot.md) | [L01](labs/L01/README.md)–[L04](labs/L04/README.md) | `make host-test`、`make test CASE=T01` |
| 阶段 2 · 用户态与调度（M2） | U 态切换、系统调用 ABI、批处理故障隔离、协作与时钟抢占 | [08–13 章](docs/index.md) · [系统调用表](docs/design/syscalls.md) | [L05](labs/L05/README.md)–[L08](labs/L08/README.md) | `make test CASE=T03`–`T07` |
| 阶段 3 · 内存、进程与文件（M3） | Sv39 分页与跨页校验、fork/exec/wait、VirtIO 块盘、easy-fs、Shell | [内存](docs/design/memory.md) · [进程](docs/design/processes.md) · [文件](docs/design/files.md) | [L09](labs/L09/README.md)–[L15](labs/L15/README.md) | `make run`、`make test` |
| 阶段 4 · 健壮性与并发（v0.4–v0.5） | 引号解析、阻塞等待、多级目录、unlink/statfs、COW/按需堆、管道重定向、离线校验 | [COW 与堆](docs/design/cow-lazy-heap.md) · [管道与 Shell](docs/design/pipe-and-shell.md) · [离线校验](docs/design/offline-image-check.md) | [L16](labs/L16/README.md)–[L19](labs/L19/README.md) | `make test`、`make upgrade-test` |
| 阶段 5 · ArceOS 双内核与高级机制 | ArceOS v0.2.0 底座、私有/共享 mmap 写回、匿名共享字通信、限时等待、日志盘恢复 | [ArceOS 入口](migration/arceos/README.md) · [映射接口](docs/design/mmap.md) · [日志恢复](docs/design/storage-journal.md) | [L20](labs/L20/README.md)–[L22](labs/L22/README.md) | `make arceos-test`、`make arceos-recovery` |

[架构与源码导航](docs/architecture.md) · [文档总览](docs/README.md) · [中文教程索引](docs/index.md) · [实验总表](labs/README.md) · [原内核命令手册](docs/teaching-kernel.md) · [验证记录](docs/verification.md)

## 代码树

同一套用户程序和共享存储 crate 通过 Cargo 依赖同时接入两个内核。完整调用路径见[源码导航](docs/architecture.md)。

```text
mini-os-learning/
├── os/                          # 原教学内核（Rust 1.85.0）
│   └── src/
│       ├── entry.S, main.rs     # 裸机入口与初始化
│       ├── trap.S, trap.rs      # 异常、中断与上下文切换
│       ├── mm/, mm.rs           # Sv39 页表、页帧分配、COW 与按需堆
│       ├── task.rs, syscall.rs  # 进程生命周期、阻塞等待与系统调用分发
│       └── fd.rs, pipe.rs, fs.rs# 描述符、匿名管道与 VirtIO 块盘接入
├── migration/
│   └── arceos/                  # ArceOS v0.2.0 迁移版内核与独立验收套件
│       ├── src/                 # 进程表、COW/mmap/匿名共享、定时器、日志盘与 Shell
│       ├── patches/, vendor/    # 固定版本底座补丁与用户异常扩展
│       └── README.md            # ArceOS 版详细架构、命令与测试说明
├── abi/                         # 共享系统调用编号、结构体与错误码（mini-abi）
├── user/                        # 共享用户库、交互 Shell 与内置命令程序（mini-user）
├── learning-core/               # no_std 纯逻辑库（ELF 解析、引号命令解析、管道环形缓冲区）
├── vfs/                         # 共享无 std 虚拟文件层（mini-vfs：路径、打开文件、配额与写回）
├── easy-fs/                     # easy-fs 文件系统、块缓存与 2 MiB 重做日志层
├── tools/fs-pack/               # 宿主端磁盘镜像打包、离线一致性检查与增量更新工具
├── labs/                        # L01–L22 递进实验说明、检查脚本与 starter/solution 补丁
├── docs/                        # 22 章中文教程、子系统设计文档、演示与迭代验证档案
├── scripts/                     # 构建、运行、QEMU 回归与文档链接校验脚本
├── tests/                       # 教学内核回归用例定义（cases.json）
├── bootloader/                  # 原教学内核 OpenSBI 固件及来源记录
└── third_party/arceos/          # 固定提交的 ArceOS v0.2.0 Git 子模块
```

## 实验环境

| 项目 | 配置 |
| --- | --- |
| 架构与语言 | RISC-V 64、Rust（`no_std` 内核与用户态） |
| 平台与固件 | 单核 QEMU `virt`、OpenSBI（ArceOS 版固定 v1.3） |
| 原教学内核工具链 | Rust `1.85.0`（见 [rust-toolchain.toml](rust-toolchain.toml)） |
| ArceOS 版工具链 | Rust `nightly-2025-05-20`（由 `migration/arceos/setup.sh` 安装到独立缓存） |
| 宿主依赖 | Linux 或 WSL2、Git、Make、Python 3、`qemu-system-riscv64`、RISC-V GNU binutils |

环境诊断与详细安装步骤见[环境说明](docs/environment.md)和[快速开始](docs/quickstart.md)。

## 构建与运行

### ArceOS 版（推荐体验完整机制）

首次运行需联网初始化子模块并安装隔离缓存内的工具链与 OpenSBI v1.3：

```bash
git submodule update --init third_party/arceos
bash migration/arceos/setup.sh
make arceos
```

进入 `mini-os>` 提示符后可依次体验管道、COW、按需堆、私有/共享映射、匿名共享通信与限时等待（输入 `shutdown` 退出）：

```text
sum 19 23 | upper | wc
cowdemo
heapdemo
vmstat map
vmstat share
vmstat relay
vmstat wait 40
shutdown
```

### 运行模式与磁盘镜像

| 命令 | 说明 | 宿主镜像 |
| --- | --- | --- |
| `make arceos` | ArceOS 无盘模式（内置命令、内存、进程、管道与共享通信） | 无盘 |
| `make arceos-journal` | ArceOS 日志盘模式（文件、多级目录、重启读回与断电恢复） | `build/arceos/disks/journal.img`（34 MiB） |
| `make arceos-disk` | ArceOS 普通盘模式（兼容原始 easy-fs 布局） | `build/arceos/disks/shell.img`（32 MiB） |
| `make run` | 原教学内核交互 Shell（使用 `Rust 1.85.0`） | `build/fs.img`（32 MiB） |

带盘演示命令、输出解读及镜像升级注意事项见 [ArceOS 迁移说明](migration/arceos/README.md) 与 [日志盘设计手册](docs/design/storage-journal.md)。

## 实验评测

在仓库根目录执行以下入口；宿主测试与文档校验可在无 QEMU 环境下运行，完整系统验证在真实 QEMU RISC-V 中执行：

| 评测范围 | 命令 | 覆盖内容 |
| --- | --- | --- |
| 宿主与文档门禁 | `make host-test fmt docs` | `mini-abi`、`learning-core`、`easy-fs`、`mini-vfs`、`fs-pack`、L19/L20 校验、代码格式与 22 章/22 实验链接 |
| 原教学内核回归 | `make test` | T01–T41 与 P01，共 42 个场景、46 次 QEMU 启动（规则见 [cases.json](tests/cases.json)） |
| 旧镜像升级回归 | `make upgrade-test` | 从历史 `v0.3`/`v0.4.1` 镜像离线升级应用并保留用户数据 |
| ArceOS 宿主与格式 | `make arceos-host-test` | 迁移验收脚本单测与 ArceOS 双工作区格式检查 |
| ArceOS 日志恢复 | `make arceos-recovery` | 临时盘上 14 次启动，覆盖提交/重放中断、损坏拒绝、孤儿回收与写错重启 |
| ArceOS 完整验收 | `make arceos-test` | 13 组检查：COW/eager 分配审计、私有与共享映射写回、匿名共享与定时唤醒、Shell、磁盘与升级 |

## 里程碑与版本

| 标签 / 分支 | 用途 |
| --- | --- |
| `main` | 当前完整双内核主干（原教学内核 v0.5 + ArceOS 迁移版 + 22 章教程 + 22 项实验） |
| `v0.1.0` / `lesson-00`–`lesson-07` | M1 冻结快照：裸机启动、SBI 控制台与基础工具链 |
| `v0.2.0` / `lesson-08`–`lesson-13` | M2 冻结快照：用户态、系统调用、批处理隔离与时钟抢占 |
| `v0.3.0` / `lesson-14`–`lesson-21` | M3 冻结快照：Sv39 分页、进程生命周期、easy-fs 与交互 Shell |
| `v0.4.0`–`v0.4.1` | 稳健性里程碑：引号解析、资源限额与离线磁盘镜像更新 |

当前项目定位为单核教学与机制验证平台：进程表上限 8 项，采用 MiniOS 自有系统调用 ABI，不包含完整 POSIX、多核调度或网络协议栈。

## 相关资源

- [ArceOS](https://github.com/arceos-org/arceos)
- [rCore-Tutorial-Guide](https://learningos.cn/rCore-Tutorial-Guide/)
- [Operating Systems: Three Easy Pieces (OSTEP)](https://pages.cs.wisc.edu/~remzi/OSTEP/)
- [MIT 6.1810: Operating System Engineering](https://pdos.csail.mit.edu/6.1810/)
- [RISC-V Privileged Specification](https://github.com/riscv/riscv-isa-manual)

## 致谢与许可

感谢 ArceOS、rCore 与 LearningOS 开源社区提供的技术底座与教学参考。

- 本项目新增源码与中文教材采用 [GNU GPL v3](LICENSE)。
- ArceOS、easy-fs、OpenSBI 等第三方组件的版本、补丁与许可边界见[第三方来源](THIRD_PARTY.md)。
- 历史版本变更见[版本记录](CHANGELOG.md)。
