# mini-os-learning

本分支正在直接迁移至 ArceOS，独立入口见 [迁移说明](migration/arceos/README.md)。下文及原 make 入口仍描述现有 MiniOS；新底座的能力以迁移记录中的实际验证为准。

2026-11-10 的 [ArceOS 用户态记录](docs/iterations/2026-11-10-arceos-userspace.md)覆盖真实 Rust/汇编用户 ELF、GETPID/EXIT、页权限异常隔离、抢占与资源回收；完整进程和文件系统迁移尚未完成。

同日后续的[异常、分配失败与进程记录](docs/iterations/2026-11-10-arceos-failure-process.md)接入用户同步异常隔离、失败回滚、eager fork、有限进程表和阻塞 wait，具体结果不与下文旧 MiniOS 的验收统计混用。

此后继续接入 [exec/execv 事务替换](migration/arceos/EXEC.md)，并将 [COW fork](migration/arceos/COW.md) 设为迁移入口默认模式：父子共享数据页，写入时复制；内核写回与分配失败也经过同一事务路径。真实 Rust 用户程序连续执行 64 轮 fork/写入/阻塞回收。[按需堆](migration/arceos/HEAP.md)已接入 BRK、首次访问缺页及跨页写回。原版[用户 Shell](docs/iterations/2026-12-01-arceos-user-shell.md) 已能从内置 ELF 目录启动命令并执行管道。[磁盘入口](docs/iterations/2026-12-01-arceos-disk-shell.md) 使用 ArceOS VirtIO 访问同格式 easy-fs 镜像，已经过三次启动读写与回收验收。

使用 Rust 在 QEMU RISC-V64 `virt` 中逐步制作的小型教学操作系统。面向学过一点 C 和计算机组成、正在学习 Rust 的学生，提供 22 章中文教程、19 项实验、可运行历史快照和真实 QEMU 检查。

当前开发版本包含兼容旧 ABI 的[阻塞 waitpid](docs/design/wait-blocking.md)、T14 千轮生命周期、T15 固定种子文件模型、T16 分配失败注入及 T17 等待/唤醒/idle 验证。[L18](labs/L18/README.md)提供独立状态机实现实验；[历史记录](docs/iterations/2026-10-03-blocking-wait.md)区分当轮实际结果和限制。最新带版本标签的发布仍为 v0.4.1；开发分支改进没有另发 Release。串口输入仍轮询，设备错误仍可能 panic。

当前源码为 **v0.5 开发版内存升级**；已发布v0.4.1仍作为历史版本。新增引号参数、八条命令历史、ls/ps/free、资源用满后的回收验证和保留数据的程序更新工具，见 [v0.4 使用说明](docs/updates-v04.md)。在 M1 启动、M2 用户系统调用及轮转/定时抢占上，加入 Sv39 独立用户页与段权限、完整用户缓冲区检查、默认COW fork/exec/wait、VirtIO + easy-fs 文件读写和正常关闭持久保存。shell 在用户态运行，外部命令从映像中的 ELF 执行。M3 仍是单核、整数现场、最多 8 个进程的教学系统；没有多核、浮点上下文、网络、GUI、完整 POSIX 或突然断电恢复。

新版正常 Shell 和分页场景使用[独立内核 Sv39 页表](docs/design/kernel-address-space.md)：内核 RX/R/RW 分段、主栈 guard、两页异常过渡，Rust/调度/idle 保持内核页表；用户页表只映射自身页和 U=0 过渡页。T24—T27 实测四种内核保护异常，T28 验证用户隔离，T29 检查整数现场。早期启动与 T01—T07 无分页课程仍保留 Bare。

上一轮文件删除/statfs 改进的[本地验收](docs/iterations/2026-10-05-file-unlink-statfs.md)为 **39 个唯一场景、42 次目标启动、70 项 Rust 和 54 项 Python 检查**，另有 6 次旧镜像升级启动及两个独立普通 Shell 入口验证；当时普通应用清单为 26 项。T14 默认千轮、T18 八轮、T37 空间回收百轮。历史远程 CI 验证的是此前 36 场景版本；[CI 收尾调整](docs/iterations/2026-10-05-unlink-statfs-ci-closeout.md)未远程执行，不能将本地通过或工作流修改视为远程通过。

本轮分层目录、统一路径和进程 cwd 的**本地完整验收已通过**：T01—T41 与 P01 共 42 个唯一场景、46 次目标启动，另外完成 6 次升级启动、文件 Shell、目录 Shell 双启动持久化和普通内存 Shell 检查；正常应用清单为 29 项。T14 使用默认千轮、T18 默认八轮、T40 目录资源循环 100 轮。GitHub PR #3 首轮 CI 在并行 fs-pack 宿主回收测试中超时；现已串行化该测试组并添加入口回归，最新远程状态见 [PR #3](https://github.com/chensz-u/mini-os-learning/pull/3)。准确结果及限制见[本轮记录](docs/iterations/2026-10-05-directory-path-cwd.md)，接口与操作步骤见[目录设计](docs/design/directory-path-cwd.md)、[ABI](docs/design/syscalls.md)和[目录使用说明](docs/directory-usage.md)。

2026-10-22 补充修复了[缓存同步的锁顺序](docs/iterations/2026-10-22-cache-sync.md)及[普通目录 Shell 验收漏洞](docs/iterations/2026-10-22-directory-shell-contract.md)。缓存修复的本地完整默认回归为 42 场景、46 次启动通过，三个普通 Shell 入口通过；验收器修复另经真实 `python3 -O` 目录 Shell 双启动验证。该批宿主门禁记录 91 项 Rust、65 项 Python 检查通过（另有 2 个供子进程调用的 fixture helper 在默认列表中 ignored），格式与文档检查通过。[PR #4](https://github.com/chensz-u/mini-os-learning/pull/4) 的精确提交 `50080d5` 已通过主验证及两个历史版本 CI，并于同日合并；远程主验证包括完整 QEMU 集合、升级和三个普通 Shell 入口。各阶段本地证据仍按原记录保留。

后续独立批次新增[读取边界修复](docs/iterations/2026-10-22-fs-io-boundary.md)及[离线镜像检查](docs/iterations/2026-10-22-fs-image-check.md)：本地 98 项 Rust、65 项 Python 检查通过，读取边界经过 debug/release 和 7 次定向/Shell 启动；更新工具新增后另完成 8 次升级启动及 1 次普通内存 Shell 启动。最终普通应用仍为 29 项。[PR #5](https://github.com/chensz-u/mini-os-learning/pull/5) 的精确提交 `3e77d98` 已通过主验证及两个历史版本 CI，于 2026-10-22 合并；远程主验证包括完整场景、升级和三个普通 Shell 入口。本地未重复完整 42 场景，也不宣称自动修复坏盘或突然断电恢复。

新的[启动配置归属修复](docs/iterations/2026-10-22-run-provenance.md)将配置与实际 ELF/bin 哈希绑定，避免把运行器环境误记为编译配置；历史构建缺少清单时明确为未知。本地 98 项 Rust、70 项 Python 和 10 次目标启动通过（eager T16、8 次升级、普通 COW Shell）。[PR #6](https://github.com/chensz-u/mini-os-learning/pull/6) 的精确提交 `7492eb4` 经主验证及两个历史版本 CI 全部通过后，于 2026-10-23 合并。

下一批补充[启动 ELF 快照](docs/iterations/2026-10-23-launch-elf-snapshot.md)和 [L19 独立块归属实验](labs/L19/README.md)。新增保护异常与运行中 ELF 替换的组合回归；[上传前验收记录](docs/iterations/2026-10-23-snapshot-lab-publication.md)分别记录本轮宿主检查、复用已归档内核的真实启动与历史构建证据。这批尚待自己的远程 CI；没有新增内核功能，也没有学生试用效果结论。

## 快速开始

在 Linux 或 WSL2 的 Linux 终端中执行，工作目录为仓库根。先按[环境说明](docs/environment.md)准备工具，项目固定 Rust `1.85.0` 和 `riscv64gc-unknown-none-elf`。Windows 工具链独立，不需要改已有 Rustlings 环境。

```sh
git clone https://github.com/chensz-u/mini-os-learning.git
cd mini-os-learning
make doctor
make host-test
make run
```

私有仓库需要访问权限。看到 `mini-os>` 后输入：

```text
help
hello
sum 10 20
writefile student.txt hello
cat student.txt
shutdown
```

hello 刻意退出 7；sum 输出 30；writefile 写 5 字节，cat 读 hello。shutdown 正常返回 Linux。首次缺少 `build/fs.img` 时 run 自动创建，后续保留已有文件；重新启动后仍能 cat student.txt。详细步骤见[快速复现](docs/quickstart.md)与 [M3 演示](docs/demos/m3-shell-and-files.md)。

## 从哪里开始学

按[教程索引](docs/index.md)从 00 章学习。先观察成果时读 [M1](docs/demos/m1-boot.md)、[M2](docs/demos/m2-tasks.md)、[M3](docs/demos/m3-shell-and-files.md)演示；实验均给出基线、步骤、应记录字段、解释题和恢复办法，其中 L02/L03/L04/L07 含 starter/solution 补丁。

M1 为 `v0.1.0` / `lesson-00`—`lesson-07`；M2 为 `v0.2.0` / `lesson-08`—`lesson-13`；M3 为 `v0.3.0` / `lesson-14`—`lesson-21`。各组章节共用该里程碑最终源码，标签不代表逐章改一套代码。旧章须切到旧快照；用独立 worktree 保存自己的练习，实际标签以 `git tag --list` 为准。发布范围见 [CHANGELOG](CHANGELOG.md)，实际检查与发布状态见[验证记录](docs/verification.md)。

| 目录 | 内容 |
| --- | --- |
| `os/` | 实际在 QEMU 执行的内核 |
| `learning-core/` | no_std 纯逻辑、ELF 校验与宿主测试 |
| `abi/`、`user/` | 共享调用约定、用户库、shell 和命令 |
| `easy-fs/`、`tools/fs-pack/` | 固定上游文件系统与专用映像打包器 |
| `bootloader/` | 已匹配 OpenSBI 固件与授权 |
| `scripts/`、`tests/` | 宿主构建/运行/检查、断言与真实日志 |
| `docs/`、`labs/` | 教程、机制设计、演示、L01—L19 实验 |

机制设计见[内存](docs/design/memory.md)、[进程](docs/design/processes.md)、[文件](docs/design/files.md)、[syscall](docs/design/syscalls.md)，报错先保留第一条关键错误，查[故障排查](docs/troubleshooting.md)。

## 检查与常用命令

离线磁盘可用 `cargo run --locked -p fs-pack --release -- IMAGE --check` 进行只读结构检查；
应用更新也会先检查临时副本，再修改文件。操作方法与限制见[镜像检查说明](docs/design/offline-image-check.md)。

| 命令 | 目的 |
| --- | --- |
| `make doctor` | 工具、固定 Rust/目标、固件摘要 |
| `make build CASE=T01` | 构建选定场景的 kernel ELF/bin |
| `make run` | 默认用户 shell，保留已有手动映像 |
| `make host-test` | 纯逻辑、文件/更新、运行器与构建产物回归 |
| `make fmt`、`make docs` | 本项目格式、22 章/19 实验、本地链接及标签 |
| `make test` | T01—T41 与 P01 共 42 个唯一 QEMU 场景；含重启阶段共 46 次启动，实际结果见本轮记录 |
| `make upgrade-test` | 用独立 v0.3 磁盘实测升级程序、保留用户文件和重启读取 |
| `make test CASE=T08` | 受控页耗尽恢复、同 VA 隔离 |
| `make test CASE=T09` | 合法/非法跨页、保护异常和后续任务 |
| `make test CASE=T10`、`make test CASE=P01` | 六轮生命周期回收、父先退出的孤儿处理 |
| `make test CASE=T11`、`make test CASE=T12` | 同映像重启持久性、自动 shell 工作负载 |
| `make fs-update` | 停止本映像的 QEMU 后更新程序，保留用户文件 |
| `make test CASE=T13` | 进程槽/fd 用满、回收重用及输出限额 |
| `make test CASE=T14` | 同次启动千轮生命周期，分别检查 Frame 与实际堆基线 |
| `make test CASE=T15`、`CASE=T16` | 固定种子文件模型、测试专用分配失败恢复 |
| `make test CASE=T17` | 阻塞等待、唤醒、等待孤儿及 idle 测试事件 |
| `make test CASE=T18` | 专用临时盘上的跨进程 fd 生命周期；默认8轮，`MINI_OS_FD_ROUNDS=1` 可 smoke，run/debug入口拒绝此场景 |
| `make test CASE=T30` | 统一 fd、dup2、共享文件偏移和标准 fd 重定向 |
| `make test CASE=T31` | 两个写者、真实空/满阻塞与 96 KiB 二进制 FIFO 校验 |
| `make test CASE=T32` | 端点 EOF/EPIPE、exec/fault 生命周期及 100 轮逐轮资源回收 |
| `make test CASE=T33` | fd/管道池耗尽、跨页写回撤销、COW、失败注入与启动门回收 |
| `make test CASE=T34` | Shell 管道、重定向、argv 保真及同一专用盘重启持久性 |
| `make test CASE=T39`、`CASE=T40`、`CASE=T41` | 路径/cwd 生命周期、目录空间与失败回滚、正常关闭与同镜像重启 |
| `python3 scripts/test_directory_shell.py` | 正常 COW Shell 的目录、路径、管道/重定向和同镜像重启 |
| `python3 scripts/check_lab18.py` | 固定本地基线的 L18 GREEN/RED/GREEN 与源码恢复 |
| `make io-error-test` | 临时只读磁盘实际写错，预期观察 kernel panic；不代表错误恢复 |
| `make fs-image` | 单独创建 fs.img；已有映像拒绝 |
| `make fs-image FORCE=1` | 显式清空并重建专用映像，先保存需要的数据 |
| `make debug CASE=T08` | 暂停 QEMU，等待 GDB 的 1234 端口 |

[v0.4.1 CI](https://github.com/chensz-u/mini-os-learning/actions/runs/37036844807) 已通过当前、旧镜像升级和两个历史版本检查；[v0.4.1 附件](https://github.com/chensz-u/mini-os-learning/releases/tag/v0.4.1)已解包校验、启动并验证重启持久性。

测试日志保存到 `tests/logs/`，最近一次调用的机器结果保存到 `build/results.json`。T02 是预期 panic；T07 的 spin 持续运行，由 runner 在三秒窗口后终止并按 observed-live 检查。宿主测试不代替机器执行，演示附件也不代替读者自己重跑。[M3 与历史版本 CI](https://github.com/chensz-u/mini-os-learning/actions/runs/36999692362) 已在 Ubuntu 22.04 / QEMU 6.2.0 通过；[v0.3.0 附件](https://github.com/chensz-u/mini-os-learning/releases/tag/v0.3.0)包含可运行内核、初始映像、固件与校验清单。

正常构建更新用户 ELF，但不改已有磁盘里的程序。使用 `make fs-update` 显式更新程序并保留用户文件；`FORCE=1` 仍是清空重建。T11/T12/T13 使用独立 test 映像，不覆盖手动 fs.img。文件容量与接口边界见[文件设计](docs/design/files.md)。

教材围绕本项目源码独立编写，机制学习参考 [rCore 官方教程](https://rcore-os.cn/rCore-Tutorial-Book-v3/)。easy-fs 直接复用固定上游，VirtIO 与堆分配使用已记录依赖，详见[第三方来源](THIRD_PARTY.md)。本项目源码与新增文字采用 [GPL-3.0](LICENSE)，第三方材料保留各自许可。

T19：`make test CASE=T19` 在独立测试盘上实测两种地址空间的 fork/exec Frame 次数，逐点注入并验证回滚与恢复；默认完整枚举、重复2次。`MINI_OS_FRAME_LIMIT=3 MINI_OS_FRAME_REPEATS=1` 仅用于 smoke。控制接口仅编译进 T19；正常 shell 不含三个 rollback 测试程序。

## v0.5 本地内存升级

普通fork默认COW；正常Shell新增`cowdemo`、`heapdemo`、`vmstat`。用户可调用MiniOS自定义`brk/sbrk`，堆首次访问清零物化；内核缓冲区同样处理COW和lazy。旧MEMINFO ABI不变。设计、ABI及限制见[内存设计](docs/design/cow-lazy-heap.md)。

`make test CASE=T20`验证功能，T21验证任务/操作窗口内Frame失败与回滚，T22验证8轮生命周期组合，T23为独立启动的复制/物理页对比。T16/T19保留明确eager分配矩阵，其余默认cow。`FORK_MODE=eager make build CASE=shell`仅用于对照，默认构建无需设置变量。测试磁盘场景T20—T22必须走test入口，不使用run/debug的手动镜像。

## v0.5 本地管道与重定向

累计管道与 Shell 改进的实际验收见[收尾记录](docs/iterations/2026-10-04-pipe-shell-followup.md)。正常 Shell 不输出逐次 timer/pipe 跟踪，以免打断命令回显；课程和测试构建保留观察证据。最新[诊断边界记录](docs/iterations/2026-10-05-shell-log-boundary.md)包含原始假失败、十次正常 Shell 重复启动及 T07/T17/T29 定向验证，未将定向验证表述为完整场景重跑。

正常 Shell 支持 `|`、首阶段 `<`、末阶段 `>`/`>>`，最多 4 个阶段。以下命令在 `mini-os>` 用户提示符下逐行执行：

```text
writefile note.txt abcXYZ
cat < note.txt | upper
cat note.txt | upper | wc > result.txt
cat result.txt
writefile append.txt A
cat note.txt >> append.txt
cat append.txt
shutdown
```

`T34` 会在独立测试盘上自动执行完整工作负载、正常关闭并用同一映像再次启动，检查 `result.txt`、追加文件和语法拒绝前的原文件内容。`make test CASE=T30` 至 `T34` 都使用测试运行器创建的专用映像；`make run` 仍使用现有手动映像。fd/管道对象、阻塞边界和限制见[管道与 Shell 设计](docs/design/pipe-and-shell.md)及[系统调用 ABI](docs/design/syscalls.md)。

## 文件删除与空间回收

正常 Shell 新增 `rm NAME...` 和 `df`。`rm` 逐项处理，任一删除或输出失败返回非零；`df` 分别显示真实位图空闲块/inode 与逻辑配额。删除名称后，旧句柄仍可访问原 inode；独立 open、dup2、fork、exec 保留相应引用，最后引用释放才回收数据、索引和 inode。同名新文件与旧句柄隔离，仍打开的删除文件继续计入24 MiB配额。

```text
df
writefile note.txt abc
cat note.txt
rm missing.txt note.txt
ls
df | cat
df > space.txt
cat space.txt
rm space.txt
```

重定向的 `df` 快照在输出写入前取得，已计入输出文件的创建/截断；报告文字随后占用空间。`make test CASE=T36` 检查引用与进程生命周期，T37检查100轮位图/实际堆/Frame恢复和失败重试，T38检查正常关闭仍打开的删除文件与同镜像只读重启。三者拒绝 run/debug 手动磁盘入口。设计及边界见[删除与统计设计](docs/design/file-unlink-statfs.md)，本轮实测见[开发记录](docs/iterations/2026-10-05-file-unlink-statfs.md)。磁盘格式保持兼容；正常关闭持久性不等于突然断电恢复。

## 分层目录与工作目录

当前源码新增 `mkdir PATH...`、`rmdir PATH...`、`pwd` 和 Shell 内建 `cd [PATH]`；`ls [PATH]` 列出当前或指定目录，目录显示为 `sub/ 0`，普通文件显示为 `note.txt 5`。`cat`、`writefile`、`rm`、重定向和 exec 共用绝对/相对路径规则。裸程序名先查 cwd，仅名称不存在时回退根；显式路径不回退。`cd` 的管道/重定向组合在创建文件或启动子进程前拒绝。

路径上限 255 字节，名称组件上限 27 字节，目录最多 8 层；支持真实目录上的 `.`、`..`、连续 `/` 及目录尾随 `/`。全树最多 64 个命名文件和目录，普通文件单个 1 MiB、全树逻辑配额 24 MiB，删除但仍打开的对象继续占配额。`df` 的 `visible_files` 仍仅统计根目录普通文件。新内核支持旧平面镜像，旧内核使用新目录树镜像不受支持；更新工具保留子树，同名根目录与程序名冲突时拒绝更新。详见[目录使用说明](docs/directory-usage.md)。

[L19：位图与块归属一致性](labs/L19/README.md)提供独立实现 starter、八项验收、参考解答和一次性镜像观察；这不等于完整坏盘修复，外部学生试用尚未开展。
