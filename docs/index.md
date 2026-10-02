# 中文教程索引

这一组章节对应 M1 启动内核。命令在仓库根目录的 Linux/WSL2 终端执行，QEMU 输出窗口还没有自己的命令行。基础章也在同一仓库中学习，用宿主测试解释 Rust 和纯逻辑。

M1 快照名为 `v0.1.0`，章节标签预定为 `lesson-00` 至 `lesson-07`。发布前通过 `git tag --list` 核对存在的标签。切换版本前先保存自己的修改；不要用强制检出覆盖练习。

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

以上章节最低工具依赖统一为[环境说明](environment.md)中的 M1 组合；第 01 章的 C 例子还使用 `build-essential` 提供的 `cc`。M1 教材按概念拆章，基础与启动源码在同一个里程碑快照中对照阅读，标签不代表八套不同内核。

每章包含小实验和参考解释。要展示整个 M1，使用[演示脚本](demos/m1-boot.md)；要排查环境，使用[环境说明](environment.md)和[故障排查](troubleshooting.md)。

后续 08—13 章计划解释用户执行、系统调用、批处理与调度；14—21 章计划解释内存、进程、文件、命令行与完整复现。这些章节及其代码不属于 M1，只有相应里程碑实现并验证后才加入索引。
