# v0.4：把已有机制用得更稳、更方便

这一版延续单核、Sv39、eager fork 和同步内核调用。重点是资源边界、命令体验与更新数据，而不是改变原 M1—M3 的历史快照。

## 直接体验

在 Linux/WSL 仓库根目录执行 `make run`，然后在 `mini-os>` 输入：

```text
ls
ps
free
writefile student.txt "hello world"
cat student.txt
writefile chinese.txt '你好 世界'
cat chinese.txt
history
shutdown
```

`ls` 显示平面目录的文件名和字节数；`ps` 显示 PID、父 PID、状态及程序名。`free` 显示内核 8 MiB 堆池的统计和 Frame 数，数字包含当前运行的命令，不是宿主 Windows/WSL 的内存统计。

`history` 保留最近八条非空执行命令（history 自身不入历史）。CSI 方向键转义序列被消费，不会混入命令；当前没有方向键选择历史。退格删除输入缓冲区中的一个 UTF-8 码点，组合字符和终端显示宽度没有完整处理。

命令最多 255 字节、16 个参数。单/双引号组合一个参数，单引号外的反斜杠转义下一个字符，`''` 是空参数。未闭合引号、末尾反斜杠和 NUL 被拒绝。没有变量展开、管道、重定向或命令替换。错误显示数字及 ENOENT/EINVAL/ENOMEM 等名字。

## 更新程序并保留作业文件

先对使用这个映像的 QEMU 输入 `shutdown`，回到 Linux 终端：

```sh
make fs-update
make run
```

更新只替换本次 apps 目录列出的 ELF 程序，添加不存在的新程序，并保留 note.txt 和其他文件。与新程序同名的已有普通数据文件会导致拒绝，避免把作业当成程序覆盖。旧程序未出现在这次 apps 中时仍保留；这不是卸载工具。

工具先检查名字、大小和 ELF 魔数；完整 ELF 结构仍由运行时 exec 验证。对已有可信 32 MiB easy-fs 映像，先复制到同目录的临时文件、检查最终容量、修改和同步副本，最后替换原映像。提交前失败不改原文件。没有对任意损坏元数据的恢复保证；异常终止可能留下 `.update-*.tmp` 副本。

`make fs-update` 持有 Linux POSIX 锁，拒绝正在被 QEMU 使用的映像；这是与 [QEMU 映像锁](https://www.qemu.org/docs/master/system/images.html#disk-image-file-locking)配合的离线更新入口。不要关闭映像锁，或在运行期间直接调用底层 `fs-pack --update`。该锁不约束忽略锁的其他文件写入程序。

普通 `make run` 不自动更新或格式化已有映像。`make fs-image FORCE=1` 仍是明确的清空重建操作。

## 资源用满后的行为

```sh
make test CASE=T08
make test CASE=T13
```

T08 在受控页预算耗尽时区分装载 ENOMEM 与坏 ELF EINVAL，再验证释放重用。T13 填满八个进程槽，包括尚未回收的 Zombie；wait 回收七个子进程后再次 fork。随后填满 13 个普通 fd，检查 EMFILE，再 close/reopen 重用。

单次终端和文件 write 都最多 64 KiB；超限返回 EINVAL。用户数据复制先检查完整区间及读写方向，再按页内连续片段复制。它减少重复查页，不代表已测得固定倍数的加速，也不保证所有同步内核调用都在 10 ms 内完成。

目录最多 64 项，单文件 1 MiB，总文件数据 24 MiB。宿主更新测试实际填满目录/总数据后检查拒绝及原文件不变；这不等同于在用户态验证所有磁盘耗尽路径。普通堆对象和上游缓存仍存在不可恢复的分配路径，没有任意 OOM 恢复承诺。

## 自己补代码

[L16](../labs/L16/README.md)练习引号状态，[L17](../labs/L17/README.md)练习系统调用限额。两个实验都提供可执行 starter/solution 补丁和失败断言。

Windows 下并行运行其他 WSL 项目时，可使用 `scripts/windows.ps1 -Distro Ubuntu-C5-20.04 -LinuxUser root -LowImpact`。它在这台机器的已有发行版中降低本次命令优先级、限制 Cargo 为一个构建任务，不改变全局配置。其他机器按自己的发行版和已配置用户填写参数。

`make upgrade-test` 在 Linux/WSL 中创建独立旧版镜像，实测更新后程序可执行、用户数据仍在和正常关闭后的重启读取；需要本地 `v0.3.0` 标签。测试构建当前源码及独立历史副本，使用独立测试磁盘，不操作手动 `build/fs.img`。v0.4.1 另修复零长度 read 的 fd/权限检查。
