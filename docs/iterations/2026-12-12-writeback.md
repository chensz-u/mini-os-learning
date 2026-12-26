# 文件同步与写回失败后的数据一致性

2026-12-12 · 基线 `1ccb63d` · 缓存修复 `ec86b9b` · 文件同步和退出清理 `2f703af`

## 如何使用

在带盘 Shell 中运行 `sync note`。文件存在并同步成功时会看到 `[shell] synced note`。没有这个文件会报告 `ENOENT`，不带路径会显示用法。该命令是内建命令，普通磁盘仍有 29 个应用。使用旧镜像时先更新内核和盘上的应用。

程序可以直接调用 `fsync(fd)`。与 `msync(addr, len, MS_SYNC)` 不同，调用者只需持有指向同一文件的普通文件描述符。ArceOS 能把其他进程通过共享映射改过的页写回。原教学内核同步文件系统块缓存。两者都不移动游标。见[系统调用](../design/syscalls.md)和[文件映射](../design/mmap.md)。

## 两处可复现的错误

| 触发条件 | 修复前 | 修改与依据 |
| --- | --- | --- |
| 普通写入已改完块缓存，向设备写回时返回 `EIO` | 宿主读块缓存为 `Xbc`，共享页仍为 `aMc`。QEMU 的读结果首字节仍是 127，应为 70 | [easy-fs](../../easy-fs/src/vfs.rs) 在文件系统锁释放后通知 [VFS](../../vfs/src/lib.rs) 本次已接受的字节。VFS 只覆盖这些字节，保留同页上其他修改，得到 `XMc`。写回错误照常返回，游标不动。未完成缓存修改时不发通知 |
| 子进程退出时，虚拟地址靠前的文件页写回出错 | 后续页被跳过，父进程等到退出后读到 `FDHF`，最后写入的 `Z` 丢失 | [退出清理](../../migration/arceos/src/memory/regions.rs) 保存首个错误并继续访问后续页。父进程收到状态 45，下一次同步得到延迟的 `EIO`，重试成功后读到 `FDHZ`。重启仍读到 `Z`，同一故障文件的第二页也保存了 `Follow` |

主动执行 `exec`、`munmap`、`MADV_DONTNEED` 或同步遇到写回错误时，调用者还有机会处理并重试。退出无法保留原地址空间，内核只能尽量写回其余页面。延迟错误按卷报告，不能识别是哪一个 fd。故障页本身仍可能丢失。

## 如何证明同步发生在退出之前

[用户程序](../../migration/arceos/apps/src/bin/map_sync.rs)用两条管道控制父子进程的先后顺序。[验收器](../../migration/arceos/shared_audit.py)给一次性测试盘注入指定类型的 I/O 错误，按实际父子 PID 检查错误、重试、退出和收取顺序。

1. 先让普通写操作收到 `EIO`，共享页和独立读取都要看到 `FDLF`。再让设备刷新失败一次，用另一个只读句柄重试。无效、关闭、管道和终端 fd 均应返回 `EBADF`。
2. 子进程映射两个文件，关闭并复用 fd 编号，分别修改三页和两页。父进程没有这些映射。它同步第一个文件时，第二页写回失败。子进程再次写已清理过的第一页，父进程改用只写句柄重试。内核在部分成功后也必须恢复各进程的写入跟踪。
3. 此时子进程仍在等待。宿主比较原始镜像中四个完整的 512 字节扇区，前三个以 `FDHF`、`Cold` 和 `Tnding` 开头，另一文件的首扇区仍保留原始 ELF 头。核对通过后才发送放行字节，排除退出清理或关机代为写回的可能。
4. 子进程再写入 `Z`、`Y`、`!`，退出时让另一文件的第一页写回失败。重启同一镜像，逐项核对 `FDHZ`、`CYld`、`Tndin!`、`!ELF`、`Follow` 和文件长度 8198 字节。两次启动后都执行只读结构检查。

早期实验中，一条只按 `write_aio` 事件触发的规则误伤了读请求。现在 [blkdebug 规则](../../migration/arceos/disk_device.py) 同时指定 `iotype`。验收日志必须显示写、刷新、写、写四次错误，三次写错误还要分别命中指定扇区。额外错误、遗漏阶段、PID 错配或意外 panic 都会失败。

## 复现与验证

在仓库根目录运行下列命令。目标实验自动创建临时镜像。

```sh
cargo test --locked -p mini-vfs --features mapped-pages --lib mapped_writeback -- --test-threads=1
python3 migration/arceos/shared_audit.py --sync
make host-test fmt
make arceos-host-test
make arceos-test
make upgrade-test
python3 scripts/test_file_shell.py
python3 scripts/test_directory_shell.py
python3 scripts/test_memory_shell.py
make test
make docs
git diff --check
```

- 宿主通过 118 项 Rust 测试和 90 项 Python 测试。ArceOS 首次运行在既有 `test_exec` 的 Python 3.8 正则解析中抛出 `TypeError`。单独运行该文件 4 项通过，未改代码或断言，再跑原入口 83 项及格式检查通过。首次异常的根因未确定。
- 从代码提交重新检出，ArceOS 的 12 组检查通过。15 份结果中的 53 次启动都核对了串口日志、ELF 和裸二进制的 SHA-256。默认门禁包含 COW 文件同步、两种 fork 模式的共享与私有映射、日志恢复和旧镜像升级。
- 原教学内核的升级验证 8 次启动和普通 Shell 4 次启动通过。12 份日志均与归档 ELF 匹配。两个使用旧内核的启动没有历史构建清单，配置来源仍记作 `unknown`。
- 原内核 `make test` 的 42 个场景通过，核对了 46 次启动的串口和内核记录。T02 仍须出现预期 panic，T07 在 3 秒观察窗口后按预期超时，T37 完成 100 轮删除和回收。
- 默认集合之外，`python3 migration/arceos/shared_audit.py --sync --eager-fork` 通过写入和重启两次启动。另用临时日志盘按[首页示例](../../README.md)执行 `writefile --map note 4 84` 和 `sync note`。关机重启后 `cat /lesson/note` 和 `cat --map /lesson/note` 都读出 `sum=84`，两次只读结构检查通过。

本地证据在 `.local-evidence/writeback-2026-12-12/`，不随源码发布。`legacy-wb-red3`、`sync-red` 和 `exit-red` 保留修复前的断言，`exit-green` 与 `cli-clean` 保留修复后日志。`qemu-proof.json` 记录默认 ArceOS 启动的哈希，`legacy-test` 和 `legacy-more` 保存教学内核与升级日志，`journal-mapped` 和 `sync-eager` 保存两项额外实验。

以上结果覆盖单核 QEMU 和指定的一次性错误。运行中的镜像快照只能证明宿主此时能读到相应数据。正常关机重启、文件同步和[断电恢复](../design/storage-journal.md)有不同的保证。持续设备故障、多页原子写和物理断电后的数据保存未在这个实验中验证。
