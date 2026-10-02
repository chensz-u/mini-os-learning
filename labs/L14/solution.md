# L14 参考解释

T11 用专用映像，第一次 writefile 建文件、写 14 个字节并关闭，随后初始 shell 的 shutdown 刷新所有脏块。第二个 QEMU 进程从相同映像挂载，cat 读出 persisted-2026。两次内核和用户内存已经不同，所以不能只用内存存活解释结果。

runner 在测试开始生成一次映像，两次 boot 之间只重新启动，不格式化。两个摘要都取于各次正常关机后；要求相等说明第二次只读没有改映像，内容正确性由 cat 输出检查。

普通 make run 保留 build/fs.img；自动 T11/T12 使用不同映像，不覆盖手动文件。更新 ELF 后普通磁盘内程序不会自动变成新程序；显式重建须承认已有文件会被清空。

本项目使用 easy-fs 缓存刷新、VirtIO 轮询写和 QEMU writethrough，没有 journaling 或 FLUSH API。不由一次正常重启推广为任意断电持久性。检查为 `make test CASE=T11`，两个 boot 日志都必须成功。
