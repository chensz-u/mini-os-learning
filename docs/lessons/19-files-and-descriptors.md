# 19：从数据块到文件名

本章回答：`open` 返回的整数怎样代表文件，读到哪里又由谁记住？前置为第 09、17—18 章，使用 M3 `lesson-19` / `v0.3.0`。命令在 Linux/WSL2 仓库根目录执行。

## 名字、inode、打开文件和 fd

根目录把文件名关联到 inode；inode 记录大小与内容块的位置。open 查找或创建 inode，并建立含 inode、offset、访问模式的 `OpenFile`。进程的描述符表保存指向该打开文件对象的引用，返回表下标 fd。名字、文件内容与 fd 是三种不同对象，fd=3 不意味着磁盘第 3 块。

在本课快照中，`os/src/fs.rs` 封装上游 easy-fs，[syscall.rs](../../os/src/syscall.rs) 将用户参数检查与描述符查询接起来。0 是输入，1/2 是控制台输出，普通 fd 在 3—15；close 不允许关闭 0—2。普通读写每次最多 64 KiB，read 在 EOF 返回 0；控制台输入当前无字节时也返回 0，shell 因此主动 yield 重试。

当前开发分支的[共享文件接口](../../vfs/src/lib.rs)负责文件对象和偏移。两套内核都已接入管道和标准描述符重定向。ArceOS 版另有[串口中断与阻塞输入](../../migration/arceos/src/console.rs)。下文命令按本章快照执行。

## 先运行，再追踪偏移

```sh
make test CASE=T11
cat tests/logs/T11.log
cat build/T11-persistence.json
make test CASE=T12
cat tests/logs/T12.log
```

T11 第一次启动运行 `writefile persistent.txt persisted-2026`，输出 bytes=14；第二次运行 `cat persistent.txt`，读出完全相同文字。两次使用 `build/test-T11.img`，不会在中间打包或格式化。JSON 记录写后与只读重启后的 SHA256，要求相等；相等补充证明第二次读取没有悄悄改映像，但文件内容仍须以实际读取断言为准。

T12 的 `fscheck` 检查不存在文件 -2、无效 fd -9、坏用户指针 -14、错误访问模式 -9。`writefile` 用 write-only/create/truncate 打开，写完成后 close；`cat` read-only 打开并循环读到 EOF。阅读 [writefile.rs](../../user/src/bin/writefile.rs)、[cat.rs](../../user/src/bin/cat.rs)与 [fscheck.rs](../../user/src/bin/fscheck.rs)，将各返回值定位到实际分支。

## 谁拥有打开文件

每个进程有自己的固定 fd 表。fork 复制表中 Arc 引用，父子对继承的同一个 `OpenFile` 共享 offset；分别 open 同名文件则得到两个独立 offset。进程 exit 清掉自己的引用，只有最后一个引用消失才销毁打开对象。成功 exec 保留描述符，当前没有 close-on-exec 标志。

读写先检查完整用户缓冲区。read 把文件字节放进内核缓冲，再写到用户可写页；write 从用户可读页取数据，再按当前 offset 写 inode，成功后推进 offset。不能拿内核权限替用户跳过边界检查。

## 文件系统边界与实验

当前只有根目录，不提供子目录、删除、重命名、目录枚举 syscall、管道或重定向。名字限 27 字节，允许 ASCII 字母数字与 `._-`，排除 `.`/`..`。单文件 1 MiB、逻辑内容总量 24 MiB、最多 64 个根目录项。上游分配器不是可恢复的任意磁盘满实现，本项目用这些限额保留块容量；限额不是对任意损坏映像的检查。

完成 [L14](../../labs/L14/README.md)，解释“重新 open 读到内容”与“重新启动读到内容”的证据差别。扩展观察：在自己的独立映像里用 writefile 两次写同名文件，第二次 truncate，cat 应只读到新内容。不要覆盖课程程序文件来试写。

讲给老师：“文件名找到 inode，open 建立 offset 和模式，fd 是本进程表里的引用。读写检查用户范围后推进 offset，close 刷新；同映像正常重启读到相同文字才是持久保存证据。”

[上一章](18-block-device.md) · [下一章](20-user-shell.md) · [文件设计](../design/files.md) · [返回索引](../index.md)
