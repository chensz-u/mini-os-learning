# MiniOS

在 RISC-V 上运行自己的用户态 Shell，从一条命令追到进程、页表和磁盘。MiniOS 用 Rust 编写，目标平台是单核 QEMU `virt`。同一套用户程序可以在两个内核上运行。

- **想看现在的系统**，从 [ArceOS 版](migration/arceos/README.md) 开始。ArceOS 提供启动、页表、调度和驱动。MiniOS 在上面实现用户进程、系统调用、COW、按需堆、私有和共享映射、管道和文件系统接入。
- **想从零读懂内核**，从[中文教程](docs/index.md)开始。课程有 22 章、22 项实验。前 19 项围绕原教学内核和共享组件。进入 ArceOS 后，可以用[真实重启记录](labs/L20/README.md)练习日志恢复，亲手实现[共享内存通信](labs/L21/README.md)和[限时等待子进程](labs/L22/README.md)。

[架构与源码导航](docs/architecture.md) · [原内核命令手册](docs/teaching-kernel.md) · [磁盘恢复原理](docs/design/storage-journal.md) · [映射接口](docs/design/mmap.md) · [文件同步与错误恢复](docs/iterations/2026-12-12-writeback.md) · [共享写回验证](docs/iterations/2026-12-12-shared-mappings.md) · [私有映射验证](docs/iterations/2026-12-12-private-mappings.md) · [日志盘验证记录](docs/iterations/2026-12-12-storage-journal.md)

## 🚀 启动 ArceOS 版

在 Linux 或 WSL2 的 Linux 终端进入当前分支的仓库根目录。需要 Git、rustup、make、Python 3、`qemu-system-riscv64` 和 RISC-V GNU binutils。首次运行需联网下载固定版本的工具与 OpenSBI。

```sh
git submodule update --init third_party/arceos
bash migration/arceos/setup.sh
make arceos
```

看到 `mini-os>` 后，逐行输入以下命令。第一条把三个用户进程连到一起，末端的 `wc` 应打印 `bytes=7 lines=1`。

```text
sum 19 23 | upper | wc
cowdemo
heapdemo
vmstat
vmstat map
vmstat share
vmstat relay
vmstat wait 40
shutdown
```

在 `vmstat map` 的输出里，`resident=0/1/0/1` 依次表示刚映射、首次读取、丢弃私有页和再次读取时的驻留状态。写入的 255 会在丢弃后恢复为 0。

`vmstat share` 让子进程修改共享页和私有页。父进程应读到 `shared=42 private=41`。`resident=10/11` 表示父进程起初只装入了第一页，读取第二页后两页都驻留。`vmstat relay` 让两个进程用一页内存交换 32 次请求与回复，最终输出 `phase=64 sum=11440`。[运行原理](docs/design/mmap.md) · [实现与验收](docs/iterations/2026-12-12-anonymous-sharing.md)

`vmstat wait 40` 让子进程等待一个无人通知的共享字。看到 `result=-110 (ETIMEDOUT)` 表示等到了期限。`elapsed_ns` 应至少为 40,000,000，实际时长还取决于时钟中断和调度。[实现与长测](docs/iterations/2026-12-15-word-deadlines.md)

`setup.sh` 使用独立缓存安装 `nightly-2025-05-20`。构建时会对固定的 ArceOS v0.2.0 子模块应用[已记录的补丁](migration/arceos/patches/arceos.patch)。看到子模块有改动时，先查[构建说明](migration/arceos/README.md)，保留自己的修改。

## 💾 选一张盘

| 在仓库根目录运行 | 用途 | 宿主上的镜像 |
| --- | --- | --- |
| `make arceos` | 内置命令、内存、进程和管道 | 无盘 |
| `make arceos-journal` | 文件、目录、重启读回及中断恢复 | `build/arceos/disks/journal.img`，34 MiB |
| `make arceos-disk` | 兼容原始 easy-fs 布局 | `build/arceos/disks/shell.img`，32 MiB |
| `make run` | [原教学内核](docs/environment.md)，使用 Rust 1.85.0 | `build/fs.img`，32 MiB |

第一次运行 `make arceos-journal` 会新建独立的日志盘。在空白工作目录下试一次写入。

```text
mkdir lesson
cd lesson
sum 19 23 > note
vmstat map note
cat --map note | wc
cat note
writefile --map note 4 84
sync note
cat ./note
shutdown
```

`vmstat map note` 修改私有页后，`wc` 仍报告 `bytes=7 lines=1`，第一次 `cat` 打印 `sum=42`。`writefile --map` 从偏移 4 开始，通过共享页改写两个字节并同步。`sync note` 演示按文件名同步，成功时显示 `[shell] synced note`。前一条命令已经同步过写入的区间。第二次 `cat` 应打印 `sum=84`。再次运行 `make arceos-journal`，输入 `cat /lesson/note`，仍应读到 `sum=84`。用 `df` 查看空闲块和文件配额。已有磁盘保留盘上的应用，编译不会自动替换它们。更新程序或从旧盘导入前，请关机并备份，按[磁盘操作说明](docs/design/storage-journal.md)执行。

日志盘在 32 MiB 文件系统前增加 2 MiB 日志区。恢复以单次文件系统修改为单位，一整条 Shell 命令可能包含多次修改。普通 32 MiB 盘仍需正常关机。

## 🧭 从哪里读代码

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

| 想弄清的问题 | 阅读入口 |
| --- | --- |
| `fork` 后父子为什么能读同一页，写入时又互不影响？ | [COW](migration/arceos/COW.md) · [按需堆](migration/arceos/HEAP.md) |
| 父进程在哪里等，异常子进程由谁收取？ | [进程管理](migration/arceos/PROCESS.md) · [阻塞等待实验](labs/L18/README.md) |
| 输入文件名后怎样找到 ELF、切换地址空间？ | [exec](migration/arceos/EXEC.md) · [目录设计](docs/design/directory-path-cwd.md) |
| 删除一个打开的文件，空间何时归还？ | [共享文件接口](vfs/src/lib.rs) · [离线块归属实验](labs/L19/README.md) |
| 写了一半就停机，重启后该读哪一份？ | [日志协议](docs/design/storage-journal.md) · [L20 恢复实验](labs/L20/README.md) |

## 🧪 验证

| 命令 | 检查范围 |
| --- | --- |
| `make arceos-host-test` | 迁移验收器和 Rust 格式 |
| `make arceos-recovery` | 临时盘上 14 次启动，含提交和重放中断、损坏拒绝、孤儿回收与写入失败后的重启 |
| `make arceos-test` | 13 组 ArceOS 检查，含 COW 与 eager 两种 fork 下的私有映射、匿名共享与定向唤醒、共享文件映射、跨进程文件同步、Shell、磁盘、升级和 I/O |
| `make host-test fmt docs` | 共享组件、原内核宿主测试、格式与文档链接 |
| `make test` | 原教学内核 T01—T41 和 P01，共 42 个场景、46 次启动 |

完整升级检查还需要[原内核工具链](docs/environment.md)和包含 v0.4.1 历史的 Git 检出。迁移检查的分组日志和内核保存在 `build/arceos-ci/`，原内核的结果在 `build/results.json` 和 `tests/logs/`。两套结果分别记录。

当前面向单核教学和实验，进程表最多 8 项。支持 MiniOS 自有 ABI，未实现完整 POSIX、多核或网络栈。磁盘实验使用项目生成的镜像，日志恢复依赖扇区写入原子性和设备刷新顺序。

## 📚 来源与许可

本项目新增代码和教材采用 [GPL-3.0](LICENSE)。ArceOS、rCore easy-fs、OpenSBI 与其他依赖的版本、补丁和许可见[第三方来源](THIRD_PARTY.md)。历史发行内容见[版本记录](CHANGELOG.md)。
