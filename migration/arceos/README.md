# MiniOS → ArceOS

此目录是独立迁移入口。底座直接使用 `third_party/arceos` 的官方 v0.2.0（`7e52baa8bed7a9dbfc59acfb9e07d3f71551d651`），完整分层见[源码导航](../../docs/architecture.md)。旧 MiniOS 的内核、用户程序和磁盘工具保留在原位置，用作兼容性对照。

单核 RV64 `virt` 的 128 MiB RAM 从 `0x80000000` 到 `0x88000000`。OpenSBI 使用低端 2 MiB，平台向 ArceOS 报告其余 126 MiB，内核映像和其他占用再从中扣除。本地平台依赖及改动见[来源记录](vendor/axplat-riscv64-qemu-virt/UPSTREAM.md)。

## 进入用户 Shell

在仓库根目录运行 `make arceos`（等同于 `python3 migration/arceos/shell.py`）。可输入 `sum 19 23 | upper | wc`、`cowdemo`、`heapdemo`、`vmstat`、`vmstat map`，最后输入 `shutdown`。自动串口验收使用 `python3 migration/arceos/shell.py --check`。[机制与验证记录](../../docs/iterations/2026-12-01-arceos-user-shell.md)

## 构建与验收

在已有 Linux/WSL 环境中执行，要求已有 rustup、make、Python3、QEMU RISC-V 和 `riscv64-linux-gnu-objcopy`：

```sh
git submodule update --init third_party/arceos
bash migration/arceos/setup.sh
python3 -m unittest discover -s migration/arceos -p 'test_*.py'
python3 migration/arceos/check.py
python3 migration/arceos/check.py --allocation-audit
python3 migration/arceos/check.py --allocation-audit --eager-fork
```

setup 将 nightly-2025-05-20、构建工具及缓存安装到 `$HOME/.cache/minios-arceos`，不更改默认 Rust 工具链。可用 `MINIOS_ARCEOS_CACHE` 指定独立绝对路径。正式构建单任务、低优先级，内核依赖使用 Cargo.lock；上游源码版本及必要工具版本不匹配时明确失败，不在构建阶段自动升级工具。

本地底座修复保存在 `patches/arceos.patch` 和 `patches/arceos.json`。构建入口只对匹配固定基线的文件应用补丁，已应用时不重复修改；遇到其他编辑或混合状态直接拒绝，不自动重置子模块。`vendor/axcpu` 是固定 0.2.2 的本地副本，增加用户异常回调，来源见 [UPSTREAM](vendor/axcpu/UPSTREAM.md)。因此当前底座是明确记录补丁的 ArceOS，不再是完全未修改的上游源码。

普通入口不包含失败注入控制；`--allocation-audit` 显式构建测试特性并执行分配失败矩阵。运行器不会从父环境偷偷继承该特性。审计后若需要保留普通内核，再运行不带参数的入口。每次运行会覆盖 `build/arceos`，需要保留的结果先归档。

用户态阶段还使用已有的 `riscv64-linux-gnu-as` 和 `riscv64-linux-gnu-ld`。`build.sh` 先构建独立 `rust-user` 程序，再构建内核及汇编探针。两份 Cargo.lock 均生效，Rust 用户程序的 target 位于内核 target 的 `user` 子目录。可用 `MINIOS_ARCEOS_TARGET` 指定另一绝对路径做受控实验；正式输出仍位于 `build/arceos`，重跑前应归档需要保留的旧日志。

固件由 setup 从官方 Release 下载到 `build/arceos`，固定 OpenSBI v1.3 及归档/二进制 SHA256，不分发在源码中。该版本同时提供 ArceOS 所需 DBCN 控制台接口与当前 QEMU 4.2.1 的 SiFive test 关机驱动；旧 OpenSBI 0.9 不支持前者，v1.6 默认配置已移除后者。本地缺省 QEMU 固件不可用，入口明确指定新固件，旧 `bootloader/opensbi-riscv64.bin` 不变。

检查入口先构建，再启动真实 QEMU；30秒超时算失败。`build/arceos` 保留构建日志、ELF/bin、串口原文及带哈希的结果。首阶段不连接任何磁盘，也不启用网络。

完整验收先运行 `make arceos-host-test`，再运行 `make arceos-test`。后者通过 [verify.sh](verify.sh) 分 13 组执行普通 COW、COW 分配审计、eager 分配审计、内置 Shell、普通盘、日志盘、旧盘升级、I/O（fd、管道、私有映射、匿名共享、满槽限时等待、串口）、eager 私有映射、eager 匿名共享、两种 fork 模式的共享文件写回和 COW 下的跨进程文件同步。每组保留日志、结果及本组最后一份内核文件，见 `build/arceos-ci/run-*/`。升级组还要求检出包含 v0.4.1 的完整历史，并安装[原内核工具链](../../docs/environment.md)。

## 已接入的范围

- ArceOS 负责 RISC-V 启动、分页、内存分配、定时器与内核线程。
- MiniOS `learning-core` 作为实际依赖，验证带引号命令、空参数、整数边界；复用 `mini-abi` 的错误码定义。
- 目标程序分配4096字节并核对校验和；两个内核线程分别返回21和34，其中一个休眠后返回，主线程收取结果。
- 使用 MiniOS ELF 校验器装载真实用户 ELF；ArceOS 负责用户页表、任务内核栈和调度。汇编与 `no_std` Rust 用户程序实际执行 GETPID/EXIT，未知调用返回 ENOSYS。
- 用户页具有 RX/R/RW 权限，用户栈不可执行且下方留有空页；空地址读取、代码页写入、栈执行、内核页读取分别以 -11 结束所属用户任务，后续程序继续运行。
- 在同一次启动中预热后执行八轮，逐任务核对返回值、异常地址、资源回收和用户忙等时的定时抢占。完整链路与限制见[用户态说明](USERSPACE.md)。

执行结果以本轮迭代记录及 `build/arceos/result.json` 为准，文件存在不代表已通过。

2026-11-09 的[基础记录](../../docs/iterations/2026-11-09-arceos-foundation.md)保留历史范围。用户态进展见 [2026-11-10 记录](../../docs/iterations/2026-11-10-arceos-userspace.md)，不能将旧 MiniOS 的全部测试视为新底座已通过。

## 当前进程阶段

用户非法指令、两种长度断点和越权 CSR 访问已隔离，内核异常仍保留 panic。可失败的用户内存所有权与任务准备路径支持 8 项进程表、EXIT、非阻塞及阻塞 wait、TaskInfo 和 YIELD。fork 默认使用 COW，`--eager-fork` 显式保留完整复制对照。真实目标测试覆盖多子进程、槽位耗尽、异常退出、坏状态指针、孤儿与资源恢复。机制、错误码和边界见 [PROCESS.md](PROCESS.md) 和 [COW.md](COW.md)。

## 程序装载、用户堆和退出

exec/execv 已接入独立新空间准备与一次提交，保留 PID、父子关系及等待对象；参数复制、失败回滚与后续调度见 [EXEC.md](EXEC.md)。纯内存入口从内置 ELF 目录装载；磁盘入口从 easy-fs 路径装载，裸命令先查 cwd，再查根目录。

按需堆已接入 BRK、按页物化和缩堆回收，另有固定种子的父子进程堆负载及分配失败审计，见 [HEAP.md](HEAP.md)。原用户 Shell 已可通过标准描述符、匿名管道和 execv 从内置目录运行命令。普通磁盘和日志磁盘共用 [mini-vfs](../../vfs/src/lib.rs) 的路径、偏移和配额逻辑。COW 已覆盖用户写缺页、内核跨页写回与失败后重试，不意味着原普通应用已整体兼容。调度/等待队列及其他模块仍有不可恢复分配路径，不宣称全局 OOM 已解决。

ArceOS 的 `axstd::process::exit` 关闭整机，不可用作用户进程 exit。本入口使用 `axtask::exit` 结束非初始用户任务，使用任务持有的 UspaceContext 进入用户态；不在内核栈 trap 保存区放置该初始现场，不启用第二套页分配器或调度器。

## 匿名共享与阻塞通信

`vmstat share` 展示同一次 `fork` 中的共享和隔离。子进程写入后退出，父进程仍能从原本未装入的页上读到 7。`vmstat relay` 在一页内存上传递 32 次请求与回复，最后检查平方和 11440。两条命令都能从无盘和带盘 Shell 运行。练习见 [L21](../../labs/L21/README.md)。

`vmstat wait 40` 在两种 Shell 中都能运行。它等待一个没有对端通知的共享字，检查实测纳秒数、超时后的通知数量和父进程资源。用 [L22](../../labs/L22/README.md) 实现同一时钟上的限时收取子进程。

```sh
python3 migration/arceos/io_audit.py --case ipc
python3 migration/arceos/io_audit.py --case ipc --eager-fork
```

IPC 默认在一次启动里预热 1 轮，再做 8 轮。要观察长时间重复登记，可在以上命令后加 `--deadline-rounds 1024`，取值 1 到 65536。父进程等子进程 10 毫秒，子进程等共享字 50 毫秒。每轮检查两种超时、递增的确认值和四项资源，长测只打印部分采样。最后一次显式通知让子进程正常退出。日志和摘要在 `build/arceos/io-audit-ipc.log` 与 `build/arceos/io-audit-ipc-result.json`。再次执行前请保留需要的日志。

运行 `python3 migration/arceos/io_audit.py --case timers` 让七个父进程和一个末级进程共用同一到期时刻。建链后，最末进程先唤醒已经集合的七个父进程，确认它们再次阻塞后再等待共享字。只有七个父进程都核对过超时结果，末级进程才能退出。测试在同一次启动中建链、收取两次，比较清理后的资源。可加 `--eager-fork` 对照。

测试用临时盘，在父进程收取退出状态前检查用户页回收，再核对定向唤醒、最后对端消失和三代进程之间的跨页传递。调度器仍按单核、每进程一个用户线程运行。不能将 `WAIT_WORD` 和 `WAKE_WORD` 当作完整 Linux futex 接口。

## 私有映射与共享写回

用 `vmstat map` 查看匿名页的驻留和丢弃。带盘时可给它传一个非空文件，或用 `cat --map FILE | wc` 按 16 KiB 窗口读取文件。`writefile --map FILE OFFSET TEXT` 从十进制字节偏移开始覆盖已有文件。它会调用 `msync`，越过文件末尾则直接报错。`sync FILE` 通过独立打开的普通文件句柄同步该文件，其他进程的共享映射也在范围内。已有镜像需要更新应用才能使用这些选项。[运行示例与限制](../../docs/design/mmap.md)

```sh
python3 migration/arceos/io_audit.py --case mmap
python3 migration/arceos/io_audit.py --case mmap --eager-fork
python3 migration/arceos/shared_audit.py
python3 migration/arceos/shared_audit.py --eager-fork
python3 migration/arceos/shared_audit.py --sync
```

前两条命令验证私有映射，第三、四条验证共享映射。两组都对照 COW 和完整复制。共享测试先注入一次写回错误，再重启同一张临时盘检查内容、文件长度和末页填充。最后一条在子进程退出前读取四个原始扇区，核对 `fsync` 的同步范围，再注入退出写回错误，重启检查后续页是否保存。分配失败路径随 `check.py --allocation-audit` 运行。

## 日志盘与恢复实验

`make arceos-journal` 使用独立的 `build/arceos/disks/journal.img`。运行 `make arceos-recovery` 会在临时卷上中断提交与重放，并检查未关闭句柄的回收和设备报错后的再次启动。14 次启动的日志还可用于 [L20 恢复实验](../../labs/L20/README.md)。导入、应用更新、只读打开和恢复前提见[日志盘手册](../../docs/design/storage-journal.md)。

## 从普通磁盘运行 Shell

在仓库根目录执行 `python3 migration/arceos/disk_shell.py`。首次启动会在 `build/arceos/disks/shell.img` 创建专用的 32 MiB easy-fs 镜像，按原系统普通应用清单写入 29 个程序和空的 `note.txt`。以后启动复用该文件，修改会保留。普通应用更新后，已有镜像继续使用原有的程序。

验收入口 `python3 migration/arceos/disk_shell.py --check` 每次新建测试镜像，通过三个独立 QEMU 进程检查创建、重启读回、删除和空间回收。旧工作区的手动镜像有独立路径。[磁盘迁移记录](../../docs/iterations/2026-12-01-arceos-disk-shell.md)

同一入口还会用三个独立临时镜像验证无效超级块、缺少 `shell` 和截断 ELF。失败日志给出阶段和 errno，验收会比较每个镜像启动前后的 SHA256。[启动与装载边界](../../docs/iterations/2026-12-12-arceos-boot.md)

只读查看已有的专用镜像时运行 `python3 migration/arceos/disk_shell.py --read-only`。文件不存在时启动器直接报错。读文件和执行程序仍可用，写入、删除和创建目录会收到 `EROFS (-30)`。旧版用户程序可能把 -30 显示为 UNKNOWN。

`--check` 还会在临时副本上测试 VirtIO 只读、扇区读写错误、关机刷新失败和重启读回。故障由 QEMU 的 blkdebug 注入，内核不提供注入接口。遇到 `disk state=aborted` 应保留原镜像，在副本上离线检查后再决定如何恢复。见[设备错误和缓存一致性](../../docs/iterations/2026-12-12-arceos-disk-io.md)。

使用 `python3 migration/arceos/disk_upgrade.py` 验证从 v0.4.1 镜像升级。普通盘和日志盘完成程序更新后，再次启动时都要读回用户数据、运行 `vmstat share` 和 `vmstat relay`，并核对整盘哈希没有变化。入口会在临时目录构建历史内核，要求本地 Git 包含历史提交，并具备原内核和 ArceOS 两套构建环境。升级自己的专用盘前先关机并备份，再用 `python3 migration/arceos/disk_shell.py --update` 更新镜像内的应用。

文件描述符与阻塞管道的目标系统验收使用 `python3 migration/arceos/io_audit.py`。可用 `--case fd` 或 `--case pipe` 选择其一。[生命周期记录](../../docs/iterations/2026-12-01-arceos-io-lifecycle.md)

详细步骤见 [迁移计划](../../docs/plans/2026-11-09-arceos-migration.md)。

普通 Shell 在输入为空时通过 `READ_WAIT` 睡眠。`python3 migration/arceos/io_audit.py --case tty` 在真实 QEMU 中用两个读者和分段串口输入验证唤醒、数据归属与传输顺序。[接收中断记录](../../docs/iterations/2026-12-01-arceos-console-irq.md)
