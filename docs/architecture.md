# MiniOS 架构与源码导航

[项目首页](../README.md) · [文档总览](README.md) · [中文教程索引](index.md) · [实验总表](../labs/README.md) · [验证记录](verification.md)

从一次 `sum 19 23 > note` 开始读。Shell 先为 `note` 打开输出，再安排子进程。子进程把输出接到 fd 1，换成 `sum` 的代码，最后把 7 字节 `sum=42` 和换行写进文件。重启后 `cat note` 能读到什么，由磁盘类型和最后一次成功提交决定。

## 两套内核怎样共享代码

```mermaid
flowchart TB
    accTitle: MiniOS 两种内核与共享文件系统
    accDescr: 同一套用户程序通过 MiniOS ABI 进入所选内核。两个内核共用文件接口和 easy-fs，ArceOS 可以选择日志盘。
    user_app["用户程序与 Shell · user"] --> abi_layer["系统调用约定 · abi"]
    abi_layer --> runtime["ArceOS 版 · migration/arceos"]
    abi_layer --> course["原教学内核 · os"]
    runtime --> files["共享路径和打开文件 · mini-vfs"]
    course --> files
    files --> fs["目录、inode、位图 · easy-fs"]
    fs --> plain["普通盘 · 两个内核"]
    fs --> redo["日志盘 · ArceOS"]
```

一次构建选择一个内核。两个内核各自管理正在运行的进程、地址空间和设备，共用代码通过 Cargo 依赖接入。原内核用根目录的 [workspace](../Cargo.toml)，ArceOS 版用[独立清单与锁文件](../migration/arceos/Cargo.toml)。这样可分别固定编译器和底座版本。

| 层次 | 两边共用的内容 | 各自负责的内容 |
| --- | --- | --- |
| 用户态 | [用户库、Shell 和程序](../user/src/)、[系统调用常量和结构](../abi/src/lib.rs) | 内置程序目录、磁盘装载和启动参数 |
| 进程 | [ELF、命令与纯逻辑](../learning-core/src/) | 进程表、调度、地址空间、用户内存访问 |
| 文件 | [mini-vfs](../vfs/src/lib.rs) 管路径、打开文件、共享偏移、配额与删除 | 每进程 fd 表、控制台、用户缓冲区 |
| 管道 | [1 KiB 环形缓冲区](../learning-core/src/pipe.rs) 管回绕、短写和读成功后的消费 | [教学内核](../os/src/pipe.rs) 保存待完成操作，[ArceOS](../migration/arceos/src/pipe.rs) 使用等待队列。两边各自管理端点 |
| 持久化 | [easy-fs](../easy-fs/src/) 管目录项、inode、位图、块缓存 | 启动时选择设备、日志层、只读策略和关机错误处理 |
| 宿主 | [fs-pack](../tools/fs-pack/src/) 打包、检查和更新镜像 | [教学内核 runner](../scripts/test.py) 和 [ArceOS 分组检查](../migration/arceos/verify.sh) 分别验收 |

`mini-vfs` 是一个 `no_std` 库。它只看得到文件和设备接口，无须把另一个内核的源码按路径编译进来。每个内核实例仍只挂载一个根卷。原内核的 [fs.rs](../os/src/fs.rs) 保留原有启动与关机策略，ArceOS 版的 [disk.rs](../migration/arceos/src/disk.rs) 把设备错误返回给挂载和关机流程。

## 跟踪一次重定向

1. [用户 Shell](../user/src/bin/shell.rs) 解析命令。[用户库](../user/src/lib.rs) 准备输出、建立管道和启动门，子进程用 `dup2` 更换标准描述符，再调用 `execv`。父进程收取各阶段的退出状态。
2. 在 ArceOS 上，[进程表](../migration/arceos/src/process.rs) 管 PID、父子关系和等待状态，[fd 表](../migration/arceos/src/process/fd.rs) 将读写分给控制台、管道或普通文件。`fork` 继承同一个打开对象，新 `open` 拿到独立偏移。成功 `exec` 保留 fd。
3. [文件系统调用](../migration/arceos/src/process/filesystem.rs) 在进程地址空间里检查路径和缓冲区。[打开文件](../vfs/src/lib.rs) 按 cwd 解析路径，限制访问模式和容量，在读结果写回用户空间成功后推进偏移。
4. [Inode](../easy-fs/src/vfs.rs) 在文件系统锁内修改数据和元数据。[块缓存](../easy-fs/src/block_cache.rs) 负责暂存脏块。普通盘直接写设备。日志盘先把被逐出的脏块放进当前事务，操作结束后统一[提交](../easy-fs/src/journal.rs)。
5. [VirtIO 适配器](../migration/arceos/src/disk.rs) 把扇区请求交给 ArceOS。应用拿到的写错误不能用一次重新执行命令来解释。日志提交标记已经落盘时，重启可能完成先前的写入。先读回并确认结果。

## 追踪进程与内存

| 观察点 | ArceOS 版 | 原教学内核 |
| --- | --- | --- |
| 进入用户态与异常返回 | [用户现场](../migration/arceos/src/userspace.rs) · [启动](../migration/arceos/src/boot.rs) | [trap](../os/src/trap.rs) · [汇编](../os/src/trap.S) |
| 等待与回收 | [PID、任务与 wait](../migration/arceos/PROCESS.md) | [阻塞等待状态机](design/wait-blocking.md) |
| 换程序 | [exec 提交边界](../migration/arceos/EXEC.md) | [任务与系统调用](../os/src/task.rs) |
| COW 和按需堆 | [用户内存](../migration/arceos/src/memory.rs) · [堆](../migration/arceos/src/memory/heap.rs) | [内存设计](design/cow-lazy-heap.md) |
| 私有和共享映射 | [系统调用](../migration/arceos/src/process/mapping.rs) · [区间和文件引用](../migration/arceos/src/memory/regions.rs) · [按需装页](../migration/arceos/src/memory/demand.rs) · [同一文件的共享页与写回](../migration/arceos/src/memory/shared.rs) | 未实现这组接口 |
| 共享内存等待 | [对象和页偏移](../migration/arceos/src/memory/anonymous.rs) · [登记、定向通知与最后对端退出](../migration/arceos/src/process/word.rs) · [双向交接实验](../labs/L21/README.md) | 未实现这组接口 |
| 限时等待 | [周期中断](../migration/arceos/src/process/timer.rs) · [子进程收取](../migration/arceos/src/process.rs) · [L22](../labs/L22/README.md) | 保留非阻塞、无限等待两种 waitpid |
| 输入和管道 | [UART 中断](../migration/arceos/src/console/uart.rs) · [管道](../migration/arceos/src/pipe.rs) | [管道与重定向](design/pipe-and-shell.md) |

在 ArceOS 上，用户任务退出要结束当前任务，不能调用会关闭整机的 `axstd::process::exit`。改动进程退出路径时，还要检查阻塞中的父进程、未关闭的管道端和已经删除名称的文件。

## 改动后的检查入口

- 用户进程、COW、懒分配和失败回滚用 [check.py](../migration/arceos/check.py)。默认 COW，`--allocation-audit --eager-fork` 用来对照完整复制。
- [私有映射](design/mmap.md)用 `python3 migration/arceos/io_audit.py --case mmap`。共享写回用 `python3 migration/arceos/shared_audit.py`。两者都能加 `--eager-fork` 对照完整复制。用 `python3 migration/arceos/shared_audit.py --sync` 观察父进程如何通过[普通文件描述符](../migration/arceos/src/process/filesystem.rs)同步子进程改过的页，并检查写回失败后的重试和退出清理。
- 描述符、管道、匿名共享和控制台用 [io_audit.py](../migration/arceos/io_audit.py)。普通盘与设备错误用 `python3 migration/arceos/disk_shell.py --check`。日志盘中断恢复用 `make arceos-recovery`。[L20](../labs/L20/README.md) 直接使用这些启动的报告和原始日志。
- 改动共享文件代码时两条路径都受影响。`make host-test` 覆盖文件对象、块与宿主工具，`make test` 验证教学内核，`make arceos-test` 验证迁移路径。完整入口和构建条件见[项目首页](../README.md)。

[教学目录](index.md) · [日志的提交和恢复](design/storage-journal.md) · [第三方代码边界](../THIRD_PARTY.md)
