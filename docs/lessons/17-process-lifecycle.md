# 17：程序怎样变成父子进程

本章回答：fork、exec、exit 和 wait 怎样组成一次完整命令执行？前置为第 11—16 章，使用 M3 `lesson-17` / `v0.3.0`。本项目每个进程只有一个执行线程，最多 8 个任务表项；命令在 Linux/WSL2 仓库根目录执行。

## 程序不是进程

程序是 ELF 文件里的代码和初始数据；进程是运行中的实例，包含 PID、父 PID、寄存器现场、地址空间和文件描述符。fork 新建实例，exec 替换该实例的程序。exec 成功后 PID 与父子关系仍在，旧 PC 和旧用户内存被替换；正常流程不再执行旧 exec 调用后的语句。

```sh
make test CASE=T10
cat tests/logs/T10.log
grep -nE 'fork_current|exec_current|wait_current|exit_current' os/src/task.rs
cat user/src/bin/lifecycle.rs
cat user/src/bin/exec_child.rs
```

预期六次 `USER child fork=0`、六次 `USER exec child exit=23`、每轮资源基线恢复，最后 `USER parent status=23 rounds=6`、`[resource] all frames reclaimed` 和 `RESULT T10 complete`。具体页数依当前构建记录。T10 的断言还验证父进程收到正的 child PID、wait 返回相同 PID 和退出码 23。

## 从同一现场分出两个返回值

trap handler 先把 ecall 的 PC 前移 4 字节，再 dispatch fork。[task.rs](../../os/src/task.rs) 找到 Free 项，为子进程逐页复制用户内存，复制父现场，令子 a0=0；父现场由 syscall 返回值写入子 PID。两个进程恢复到同一条下一指令，然后由返回值进入不同分支。表项满或页复制失败返回 EAGAIN。

lifecycle 每轮先把 `0x7fc000` 写为 55。子进程验证继承的 55，再改为 99；父 wait 后仍读到 55。它检验的是 eager copy 后的独立数据。若只是复制页表项而仍指向父物理页，99 会污染父数据，父断言应失败。

## 替换、退出与等待

子调用 `exec("exec_child")`。内核检查命令字符串、拆参数、校验 ELF 并建立新地址空间，成功后设置新 PC、sp、argc/argv。失败返回负错误，旧程序仍存在；成功路径由 trap 直接恢复新现场。`exec_child` 打印后返回 23，用户入口再调用 exit。

exit 记录退出码，标为 Zombie，立即丢弃用户地址空间。Zombie 是“不再调度、仍保留结果”的状态，不代表用户页仍全部保留。父进程 wait 找到属于自己的 Zombie，把四字节 i32 退出码写回有效的可写用户范围，再清空表项。

内核 wait 在子仍活跃时返回 EAGAIN；[用户库](../../user/src/lib.rs)的 waitpid 循环在 EAGAIN 后 yield。这里没有把一个等待中的内核栈帧挂起，单个启动栈因此仍适用。无匹配子进程返回 ECHILD（-10）；坏状态指针返回 EFAULT，并保留退出记录供下次有效 wait。

## 动手和边界

当前源码演进：上面的 EAGAIN/yield、fork 错误与 ASCII 参数描述属于 `v0.3.0` 教学基线，历史标签不变。当前 fork 区分表满 EAGAIN 与页分配 ENOMEM，命令支持引号和转义；新用户 waitpid 优先调用 `WAITPID_BLOCK=1004`，进入 Waiting 后由内核完成扫描写回结果，仅遇 ENOSYS 才退回原来的 260/yield。Waiting 父仍活着；写回失败保留 Zombie；等待中的孤儿仍能收取自己的子结果。当前机制见[进程设计](../design/processes.md)和[阻塞等待设计](../design/wait-blocking.md)，不要把新行为记作旧标签已具备。

完成 [L12](../../labs/L12/README.md)，说明父子各从哪里继续、哪句保证内存分离；完成 [L13](../../labs/L13/README.md)，记录 exit 释放与 wait 回收记录的不同位置。P01 补充检查父先退出：子 parent=0、标为 orphan，不收养成自身的子；无子 wait 返回 -10，孤儿 exit 自动回收。当前 eager fork 复制全部已映射用户页，未实现 COW。参数使用 ASCII 空白分隔，总命令 255 字节、至多 16 个参数；引号、管道、重定向属于后续接口设计。

讲给老师：“fork 复制现场和用户页，父得到子 PID，子得到零。子 exec 后进入新 ELF，exit 保留 23 这个结果并释放用户页。父 wait 读结果后清掉表项，六轮都回到父进程资源基线。”

[进程设计](../design/processes.md)给出状态和接口；机制延伸见 [rCore 第五章](https://rcore-os.cn/rCore-Tutorial-Book-v3/chapter5/index.html)。

[上一章](16-memory-isolation.md) · [下一章](18-block-device.md) · [返回索引](../index.md)
