# 中文教程索引

当前提供 00—13 章与 L01—L08：M1 解释基础和启动，M2 解释用户程序、系统调用与任务调度。命令在仓库根目录的 Linux/WSL2 终端执行，QEMU 输出窗口还没有自己的命令行。基础章在同一仓库中学习，用宿主测试解释 Rust 和纯逻辑。

M1 快照为 `v0.1.0`，章节标签 `lesson-00` 至 `lesson-07`；M2 快照为 `v0.2.0`，章节标签 `lesson-08` 至 `lesson-13`。通过 `git tag --list` 核对存在的标签。每组章节共用该里程碑最终源码，阅读不同机制时从同一快照定位文件。切换前先保存自己的修改；实验用独立 worktree，不覆盖练习。

```sh
git status --short
git tag --list
git switch --detach v0.1.0
```

| 章节 | 阶段 / 章节标签 | 前置条件 | 运行入口 | 主要观察 |
| --- | --- | --- | --- | --- |
| [00：这台电脑里，谁在执行谁](lessons/00-overview.md) | 0 / `lesson-00` | 一点 CPU、程序概念 | `make run CASE=T01` | 宿主环境、QEMU、固件和内核的两层关系 |
| [01：地址、栈和堆](lessons/01-memory-basics.md) | 0 / `lesson-01` | 00；变量、函数 | `make host-test` | 对象生存期、固定数组与启动栈 |
| [02：刚好够用的 Rust](lessons/02-rust-basics.md) | 0 / `lesson-02` | 01；结构体、数组 | `make host-test` | 借用、`Option`、`Result` 与错误分支 |
| [03：库和能启动的程序](lessons/03-library-and-kernel.md) | 0 / `lesson-03` | 02 | `cargo test -p learning-core` | 纯逻辑库不负责机器入口 |
| [04：可复现的目标环境](lessons/04-environment.md) | 1 / `lesson-04` | 03；能操作 Linux 终端 | `make doctor` | 固定版本、目标架构、固件摘要 |
| [05：源码变成可执行文件](lessons/05-build-and-link.md) | 2 / `lesson-05` | 04 | `make build CASE=T01` | ELF、裸二进制、入口和链接段 |
| [06：CPU 进入第一段 Rust](lessons/06-entry-and-stack.md) | 2 / `lesson-06` | 05；GDB | `make debug CASE=T01` | 设置 `sp`、进入 Rust、清零 BSS |
| [07：内核输出第一句话](lessons/07-console-and-panic.md) | 2 / `lesson-07` | 06 | `make test` | SBI 字符输出、正常结束与 panic |
| [08：让内核运行一个用户程序](lessons/08-user-mode.md) | 3 / `lesson-08` | 05—07；栈 | `make test CASE=T03` | 用户 ELF、sret、U 态与 exit |
| [09：系统调用不是普通函数调用](lessons/09-syscall-abi.md) | 3 / `lesson-09` | 08 | `make test CASE=T04` | 参数寄存器、错误码、区间检查 |
| [10：一个程序出错，后面的程序还要运行](lessons/10-batch-and-fault.md) | 3 / `lesson-10` | 08—09 | `make test CASE=T05` | 固定任务表、用户异常与续行 |
| [11：暂停一段程序，要保存什么](lessons/11-trap-context.md) | 4 / `lesson-11` | 09—10；寄存器 | `make test CASE=T06` | 272 字节上下文与内核栈前提 |
| [12：用户主动让出 CPU](lessons/12-yield-scheduling.md) | 4 / `lesson-12` | 10—11 | `make test CASE=T06` | 协作轮转与顺序断言 |
| [13：任务不配合，时钟仍然切换它](lessons/13-timer-preemption.md) | 4 / `lesson-13` | 11—12 | `make test CASE=T07` | 10 ms 时钟、peer 进展与限时观察 |

以上章节最低工具依赖统一为[环境说明](environment.md)中的 M1 组合；第 01 章的 C 例子还使用 `build-essential` 提供的 `cc`。M1 教材按概念拆章，基础与启动源码在同一个里程碑快照中对照阅读，标签不代表八套不同内核。

各章包含动手入口与口述解释。展示阶段成果使用 [M1 演示](demos/m1-boot.md)和 [M2 演示](demos/m2-tasks.md)，接口查 [M2 syscall 表](design/syscalls.md)，环境问题查[环境说明](environment.md)和[故障排查](troubleshooting.md)。

## 实验路线

实验说明位于当前完整版本，独立 worktree 切到指定基线。L01—L04 的基线不会包含这些新实验文件，所以 README 使用 LAB_DIR 保存原仓库的绝对路径。

| 实验 | 基线 | 类型 / 检查 |
| --- | --- | --- |
| [L01：值与地址](../labs/L01/README.md) | `lesson-07` | 宿主 C 程序；对象值与合法指针 |
| [L02：十进制解析](../labs/L02/README.md) | `lesson-07` | starter / solution；溢出拒绝 |
| [L03：no_std 与 core](../labs/L03/README.md) | `lesson-07` | starter / solution；宿主与裸机目标差异 |
| [L04：启动日志](../labs/L04/README.md) | `lesson-07` | starter / solution；运行位置与恢复 |
| [L05：write 边界](../labs/L05/README.md) | `lesson-13` | 运行与源码观察；参数、返回值、错误分支 |
| [L06：批处理故障](../labs/L06/README.md) | `lesson-13` | 运行与源码观察；非法指令、断点、下一任务 |
| [L07：yield 顺序](../labs/L07/README.md) | `lesson-13` | starter / solution；协作与预期顺序失败 |
| [L08：时钟抢占](../labs/L08/README.md) | `lesson-13` | 运行与源码观察；持续任务与 observed-live |

14—21 章与 L09—L15 计划解释内存、进程、文件、命令行与完整复现；不属于 M2 已交付范围，后续实现并验证后再加入。M2 的物理槽位与 syscall 区间检查尚未实现 Sv39 地址空间隔离。
