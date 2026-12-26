# 2026-10-04：统一文件描述符、匿名管道与 Shell

## 范围与源码基线

本轮在 `feat/v04` 的工作副本中实现 MiniOS 自定义的统一 fd 对象、固定容量匿名管道、`dup2`、`execv` 参数向量、阻塞式管道读写，以及 Shell 的输入/输出重定向和多阶段管道。保持单核、共享内核栈和 syscall 边界挂起模型；不扩展到完整 POSIX、后台任务、网络或多核。开始时的 HEAD、差异和源码清单保存在 `.local-evidence/pipe-and-shell-2026-10-04/`。

## 设计要点

- 每个 fd 槽持有对象引用；控制台、普通打开文件和管道端点按对象类型分派读写。fork 复制引用，exec 保留引用，dup2 原子替换目标槽，close/exit 释放各自引用。独立 `open` 有独立偏移，复制的文件对象共享偏移。
- 匿名管道使用固定 1024 字节缓冲区和有代际的固定池。空管道等待写端，满管道等待读端；最后写端关闭后排空再返回 EOF，最后读端关闭后返回 EPIPE。本轮不实现 SIGPIPE，也不承诺 PIPE_BUF 原子性。
- 挂起操作保存所属任务、管道句柄、用户地址和进度；离开 syscall 前清理局部状态，唤醒后在等待任务的地址空间中再次检查条件并完成短读/短写。用户缓冲区先验证/准备，再提交管道数据。
- Shell 先完整解析和校验命令，再创建资源；最多四阶段，支持未引用的 `|`、首阶段 `<`、末阶段 `>`/`>>`，保留引号、反斜杠、空参数和 UTF-8。多阶段进程通过启动门控避免 fork 部分失败后遗留已启动的阻塞程序；整体状态取最后阶段退出码。

## 主要修改

- `abi/src/lib.rs` 增加 MiniOS 自定义 `PIPE=1006`、`DUP2=1007`、`EXECV=1008`、`EPIPE=-32`、`ENFILE=-23` 和追加打开标志；`os/src/fd.rs`、`os/src/pipe.rs` 提供对象 fd 表、6 槽代际池和每槽 1024 字节环形缓冲区。
- `os/src/task.rs`、`os/src/syscall.rs`、`os/src/trap.rs` 接入 fd 继承/关闭、阻塞读写、完成唤醒、`dup2` 和 argv exec；`os/src/fs.rs` 增加每次写入追加到当时 EOF 的行为。等待记录不保留共享内核栈上的 Rust 调用帧。
- `learning-core/src/pipeline.rs` 实现有界解析；`user/src/lib.rs` 提供管道、fd、execv 和短写循环封装；Shell 支持输入、截断/追加重定向及最多四阶段管道。`cat` 变成裸字节过滤器，新增 `upper` 与字节/换行计数 `wc`。
- `scripts/test.py` 为每次启动保存 argv、UTC 时间、退出/超时、内核 ELF、用户程序、镜像前后和源码摘要；T34 聚合记录把两次启动与同一镜像串联。`scripts/pipe_acceptance.py`、`scripts/test_harness.py` 加入场景链和负例检查；`scripts/run.py` 拒绝把 T30–T34 直接跑到手动镜像。
- ABI、设计、Shell 章节、README 和运行说明已更新，新增 [管道与 Shell 设计](../design/pipe-and-shell.md)。

## 实际验证

正式命令为 `make test`，使用 `Ubuntu-C5-20.04`、Rust 1.85.0、QEMU 4.2.1、单构建任务、`nice -n 19 taskset -c 0` 和独立 Cargo target。调用前清除了轮数覆盖环境变量。结果集有 T01–T34 与 P01 共 35 项，全部通过、没有重复或缺项；T14=1000 轮、T18=8 轮、T19 使用 eager、limit=0、repeats=2。T02 的预期 panic 和 T07 的 live-observation 超时仍按原语义验收；T30–T34 没有把超时算通过。

| 场景 | 本轮 QEMU 结果 |
| --- | --- |
| T30 | `dup2`、文件偏移共享/独立、标准 fd 替换/关闭、EOF/EPIPE 与错误 fd 验收通过。 |
| T31 | 空读和满写实际 park/resume；两写者完成 98304 字节二进制 FIFO 流，校验和 11644762；Frame 与堆从 24 / 113680 恢复到相同值。 |
| T32 | 100 轮端点创建、dup、exec、关闭、EOF/EPIPE、故障退出；每轮精确恢复至 Frame=25、heap=121248，fd/管道槽可复用。 |
| T33 | 中间表已安装后注入 ENOMEM，记录 install=1、undo=1，Frame/堆/数据页/表页/叶映射逐项恢复；SharedFrame 发布失败释放已取得的 Frame，关闭注入后重试成功；6 个启动门控等待者在 fork 部分失败后均退出并回收。 |
| T34 | 正常 Shell 通过真实独立进程完成输入、`>`、`>>`、多阶段过滤、参数引用/空参数/UTF-8/字面运算符及错误语法检查；shutdown 后在同一测试镜像重启读回文件。两次启动间 SHA 连续，第二次只读启动前后镜像 SHA 均为 `a9ed27ad8aa5b830854bdd4cd2cfa5291061a512103e3ce959aa8a8ec1f4e3e2`。 |

其他检查：`make host-test` 通过 60 个 Rust 测试（1 个被标记 ignored）和 37 个 Python 回归；`make fmt` 通过；`make docs` 检查 22 课、18 个实验、98 份文档和 9 个 Mermaid 块通过；`git diff --check` 退出码 0。`make upgrade-test` 通过 v0.3 数据保留、只读启动、应用更新、旧内核/新应用兼容及重启验证。升级运行用临时镜像和独立旧版本 target。

随后执行 `make build CASE=shell`，确认 `FORK_MODE=cow`，用独立 `build/test-normal-shell.img` 实际启动普通 Shell，运行 `cat | upper | wc > file`、`cowdemo`、`heapdemo` 和 `vmstat`；实测 mode=0、内核映射无 RWX/用户叶映射且 guard 未映射。普通 app 清单为 24 项，不含测试程序；`riscv64-linux-gnu-nm -a build/kernel.elf` 未发现 test_hooks、pipe_probe、frame_audit 等测试控制符号。

## 复现后修正的问题

1. T32 的真实 execv 回归最初观察到新程序入口 `argc=0`。原因是成功 EXECV 后 trap 公共返回路径仍把 syscall 返回值写回 a0，覆盖了新用户上下文的 argc。修正在成功 exec 时保留新上下文寄存器；T32 argc 检查与 T34 的复杂参数 QEMU 场景通过。前后日志保存在证据目录 `qemu-T32-argv-check.log` 与 `qemu-T32-argv-fixed.log`。
2. 首次完整回归的 T12 `fscheck` 真实 QEMU 失败：坏 fd 与坏 READ 地址同时出现时由原有 `EFAULT=-14` 变成 `EBADF=-9`。统一 fd 改造把 fd 查找移到了用户地址验证之前。将 READ 地址范围验证移回 fd 查询之前后，T12 同一复现通过；没有放宽 T12 断言。RED 与 GREEN 日志分别为 `failure-T12-user-panic/T12.log` 和 `T12-fix-green-evidence/T12.log`。
3. `upgrade-test` 两次 RED 都来自旧磁盘仍带 v0.3 的 `cat` 二进制（内容前缀 `[cat] ` 且补换行），测试却要求新 `cat` 的裸字节输出。检查旧 tag 源码和日志后，仅把旧应用阶段断言改为旧输出格式；新应用阶段仍要求裸输出，最终 `make upgrade-test` 通过。两个 RED 阶段日志也保存在证据目录。

T33 的第一次测试假定成功重试后缩堆会删除空的中间页表，观察到两个空表页保留。源代码行为和撤销路径证据分开后，测试记录成功重试允许保留的两张空中间表；注入失败路径本身仍要求逐项精确恢复，没有发现管道或撤销内核缺陷。

## 证据与磁盘状态

- 本地证据（不随 Git 仓库分发）：`.local-evidence/pipe-and-shell-2026-10-04/full-default-suite-verified/results.json` 保存完整结果，同行目录保存原始日志和每次启动 JSON；其中 `T34.run.json` 保存两阶段元数据。普通 Shell 原始运行记录为 `.local-evidence/pipe-and-shell-2026-10-04/normal-shell-final/normal-shell.run.json`。这些是工作副本中的证据入口，干净检出后应重新运行测试获取自己的日志。
- 源码仍未提交，branch=`feat/v04`、HEAD=`5eccb70fae7d69d6210c44af3b42d2e3f6fddfb7`。运行关联的代码/测试源码摘要为 `3c44b22b218520c81535321481869dca6665b0c70acb68a02bca0163cbb5827b`；最终工作区文件清单与 tracked diff SHA 在 `.local-evidence/pipe-and-shell-2026-10-04/source-final-manifest.json`。
- v0.4 工作区 `build/fs.img` 开始与结束均不存在；主仓库手动镜像始终为 SHA256 `05e3470688980223d43a202ef893a7c06d26005d7b212945b6825c11676d465d`。本轮只创建 `build/test-*.img` 独立镜像，没有 push、commit、PR、发布或远程改动。

## 限制

这是面向教学的单核实现。控制台无输入仍按既有轮询语义处理，和管道 EOF 不同；读写允许短读/短写；错误只返回 EPIPE，不发送 SIGPIPE；没有验证 PIPE_BUF 原子性、多核并发、真实硬件时序或文件系统断电一致性。固定 6 槽管道池耗尽会返回资源错误。Shell 限制为最多 4 阶段、255 字节命令行和每阶段 16 个参数；不支持后台任务、变量展开、通配符、命令替换、`;`、`&&` 或 `||`。

## 覆盖范围勘误（2026-10-04 后续复核）

上文 T32 的“100 轮端点创建、dup、exec、关闭、EOF/EPIPE、故障退出”把一次性路径和循环路径写在了一起，不能作为当时每条路径均重复 100 次的证据。复核上轮源码和原始日志后，确认当时只有 `buffered_eof(100)` 在循环中；exec 成功、exec 失败保留 fd、故障退出和直接 EPIPE 各执行一次。本节不改动旧日志。本轮已在 `pipe_lifecycle` 中把 exec 成功/失败、fd/dup2 替换、EOF/EPIPE、关闭最后端点唤醒、故障退出释放端点都纳入 100 个有序轮次，并逐轮检查资源恢复；本轮日志及结果见 `docs/iterations/2026-10-04-pipe-shell-followup.md` 和 `.local-evidence/pipe-shell-followup-2026-10-04/`。

上文 T31 的两个写者都参加了传输，但旧门控会等第一个写者完成后才放行第二个，因此不能证明两者同时竞争。本轮 T31 新增的 competition 子场景先确认两个写者都因满管道进入 Waiting，再开始排空，分别核对每个写者的序号、字节数和校验和；不假定 `PIPE_BUF` 原子性。旧 T31 日志仍保留为原始历史证据。
