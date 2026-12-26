# ArceOS 普通应用与进程信息

迁移磁盘采用原构建入口的 29 项普通应用清单，另保留初始空文件 note.txt。打包时记录每个 ELF 的长度与 SHA256。第三次启动时由磁盘上的 ls 逐项核对实际名字与长度。已有交互镜像继续保留创建时的程序与数据。

在初次运行中，ps 将 Shell 和自己的程序名都显示成 arceos。fscheck 遇到无效读取地址和无效描述符的组合时收到 EBADF，原 MiniOS 约定返回 EFAULT。两处差异都在实际串口中复现。

进程现在保存固定长度的程序名。fork 继承名字，exec 在新地址空间和现场全部就绪后提交新名字；解析或分配失败会继续使用旧名字。单核 TASKINFO 把执行系统调用的进程标为 running，把已经真正阻塞的任务标为 waiting，其他可运行进程标为 ready。READ 先检查长度和输出地址范围，再查找文件描述符，零长度调用保留地址上界与描述符检查。

运行 `python3 migration/arceos/disk_shell.py --check`。第三次启动核对 ls、ps、free、badsys、fscheck、capacity、lifecycle、hello、exec_child、两个地址隔离程序及 peer 的实际输出。fault 与 breakpoint 的原因码分别为 2 和 3，两个子进程都以 -11 退出；随后的 sum 正常输出 3。capacity 用尽进程槽和 13 个普通描述符后回收再用，lifecycle 完成 6 次 fork/exec/wait。spin 属于永久运行的示范程序，本次只核对其磁盘条目。

本地证据位于 `.local-evidence/arceos-delivery-2026-12-01/original-apps-red` 和 `original-apps-compat`。三次启动都经过宿主只读磁盘检查。
