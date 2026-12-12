# 2026-12-12 · ArceOS 共享文件映射与同步写回

基线为 #10 合并后的 `0c38721`，以下本地验证使用代码提交 `b0e494fb3de31758200a2fc6a3f1ae7a645457a7`。构建使用独立目录，磁盘实验使用临时副本。接口和操作示例见[文件映射](../design/mmap.md)。

## 这次改了什么

带盘的 ArceOS 内核接受 `MAP_SHARED` 和 `msync(MS_SYNC)`。`writefile --map FILE OFFSET TEXT` 可以在文件内按字节覆盖，不创建文件，不扩展长度。无盘内核和原教学内核保留原有能力。普通磁盘的应用清单仍为 29 项，`map_shared` 只装入测试盘。

[区域管理](../../migration/arceos/src/memory/regions.rs)记录权限上限。[共享页索引](../../migration/arceos/src/memory/shared.rs)按文件对象和偏移复用物理页。[VFS](../../vfs/src/lib.rs)在文件读写时与驻留页交换已完成的字节。共享页首次写入时标脏，写回后在进程表锁内重新保护所有干净别名。子进程此后再写，退出时仍能识别修改。关闭 fd、删除文件名、同名新建都不会把旧映射转到新文件上。

## 开发中复现的失败

1. 新接口实现前，QEMU 中 `MAP_SHARED` 返回 `-22`，旧 `writefile` 也不接受新语法。原私有映射测试中用于检查非法标志的 `1` 现已合法，负例改为同时设置 `MAP_PRIVATE | MAP_SHARED`。
2. 开发版在跨页复制失败后留下了弱引用。用同一 fd 读取 6 字节，目的地址取最后一个文件页末尾前三字节。下一整页在 EOF 外，调用返回 `EIO`，两页驻留位都是 0，实际堆却从 349,602 增到 349,634 字节。物理页已经释放，弱引用仍保留 32 字节的分配，直到映射释放或索引槽被复用。
3. 现在最后一个页引用释放时会清掉对应的弱索引项。相同操作失败前后，页总量、堆字节、用户数据页和页表页均为 `[932, 349842, 15, 4]`。原 fd 仍从头读出 `ZQDE`，映射原位重新装页成功。两种 fork 模式都通过。比较以每次运行自己的基线为准。
4. 早期日志检查只认退出与设备错误，错误顺序、缺失子进程事件等反例得到假成功。[验收器](../../migration/arceos/shared_audit.py)现在逐行关联 PID、fork 模式、地址空间切换、设备错误、资源恢复和重启数据。[反例](../../migration/arceos/test_shared.py)覆盖漏行、错序、错值、重复及资源偏差。

## 复现和本地结果

在已配置的[迁移环境](../../migration/arceos/README.md)中，从仓库根目录执行以下命令。前两条可单独定位共享映射问题，完整检查已经包含这两项。

```sh
python3 migration/arceos/shared_audit.py
python3 migration/arceos/shared_audit.py --eager-fork
make arceos-host-test
make arceos-test
```

- `make arceos-host-test` 通过 79 项 Python 检查及格式检查。从干净副本执行 `make arceos-test`，11 组、14 份结果、51 次 QEMU 启动通过。逐份核对串口日志、ELF 和 bin 的 SHA256。共享组位于 `build/arceos-ci/run-*/shared/` 和 `shared-eager/`，各有首启和重启日志，报告记录故障扇区、应用哈希及重启前后的磁盘哈希。
- [用户程序](../../migration/arceos/apps/src/bin/map_shared.rs)用两条管道协调父子。父进程同步后子进程再次写入，最后从 8,198 字节的文件中读出 `ZQDEU`、`Y`、`XK`，EOF 后填充为零。一次定点设备写入失败使 `msync` 返回 `-5`，随后原地重试成功。两种模式各有 8 轮同名重建与最后引用回收，页、堆、数据页、页表页、空闲块和空闲 inode 都回到本次预热基线，打开描述数和已删除文件数归零。
- 普通盘 Shell 先改写 `sum=42`，再验证越界修改被拒且内容仍是 `sum=84`。另用临时日志盘执行首页示例，重启后 `cat` 与 `cat --map` 均读出 `sum=84`。两次关机后离线检查均通过。
- `make host-test fmt`、`make test`、`make upgrade-test` 和原教学内核的 `scripts/test_file_shell.py`、`scripts/test_directory_shell.py`、`scripts/test_memory_shell.py` 均通过。默认集合的 42 个场景全部通过，核对了 46 份启动日志及对应的内核记录。宿主新增带 `mapped-pages` 特性的按位置写回检查。

## 跨页失败的含义

另一次普通盘实验使用 8,717 字节的 `ledger`。偏移 8,189 处覆盖 `XYZabc`，向第二个目标页的首个扇区注入一次写错误。`writefile --map` 返回 `EIO`，阶段退出 1。解除映射时内核又尝试写回。普通读取及重启后的映射读取均与预期的 8,717 字节完全一致，包括区间外原文。**收到 EIO 应先读回内容，再决定是否重试。** 这个结果只适用于本次单次故障，不保证持续故障后数据完整。

共享页依赖单核和进程表互斥。未实现匿名共享映射、异步同步或整段写入原子性。磁盘同步和断电时的恢复仍取决于[存储层](../design/storage-journal.md)。
