# ArceOS 磁盘 Shell 与空间回收

2026-12-01。原版 Shell、命令 ELF 和普通文件现在可以存放在同一张 easy-fs 磁盘中。迁移内核使用 ArceOS 的 VirtIO 块设备和 DMA 接口，沿用 MiniOS 的 512 字节块、32 MiB 磁盘格式、目录、配额和最后引用回收逻辑。

## 进程与文件

进程持有工作目录和文件描述符表。fork 继承目录和打开文件对象，exec 使用当前目录解析程序名。只有无斜杠的名称在当前目录找不到时才尝试根目录。内核在可能创建或截断文件之前预留描述符槽和对象空间。文件读取在用户写回成功后推进共享偏移。close、dup2 替换和 exit 释放本进程持有的引用。

同一套 easy-fs 服务由两个内核使用。原内核的设备发现与 identity-mapped DMA 代码搬到了 `os/src/fs_device.rs`。ArceOS 适配在 `migration/arceos/src/disk.rs`。两者共享 `os/src/fs.rs` 的挂载、目录、文件与空间统计。

## 目标系统验证

执行 `python3 migration/arceos/disk_shell.py --check`。这条命令从零创建包含 18 个普通应用及空 `note.txt` 的专用磁盘。每次启动都从磁盘装载 Shell。每条外部命令核对父子 PID、exec、退出和 wait。每次正常关机后，宿主运行 `fs-pack IMAGE --check` 检查块与 inode 所有权。

| 启动 | 实际操作 | 验收依据 |
| --- | --- | --- |
| 1 | 建立 lesson 目录，在其中运行 `sum 19 23 > note` | `pwd` 为 /lesson，`ls` 返回 note 7，管道读回 7 字节和 1 行 |
| 2 | 同一磁盘重启，进入 lesson，读取及删除 note，再删除目录 | `cat note` 返回 sum=42；删除后可用块、inode 和逻辑字节恢复初始值 |
| 3 | 再次启动，查询已删除的目录 | ls 返回 ENOENT、退出 1；df 与创建前逐字段一致 |

首次三次启动中，文件写入后已分配 inode 为 22、数据与索引块为 2084。删除后和第三次启动分别为 20 和 2082。宿主检查未发现位图与引用关系不一致。正式运行的 ELF、每次磁盘与串口 SHA256、df 快照、离线检查结果保存在 `build/arceos/disk-shell-result.json`。证据归档在本机 `.local-evidence/arceos-delivery-2026-12-01/`。

旧内核执行 `make host-test`、`make test CASE=T41` 通过。共享文件服务的宿主用例模拟目的缓冲区返回 ENOMEM，再次读取获得完整原文，偏移保持正确。迁移前的纯内存 Shell 在磁盘重定向命令上失败，原始串口记录为 `disk-red-serial.log`。

此轮验证正常关机持久性。块设备接口沿用 easy-fs 的同步读写契约，设备运行中故障和突然掉电的恢复尚未验证。
