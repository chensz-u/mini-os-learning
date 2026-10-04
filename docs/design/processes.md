# M3 进程与执行接口

当前源码延续 M3 的进程模型，并新增系统调用边界上的阻塞 wait；原快照为 `v0.3.0`，已发布 `v0.4.1` 仍使用原来的轮询等待。实现位于 [task.rs](../../os/src/task.rs)、[trap.rs](../../os/src/trap.rs)、[syscall.rs](../../os/src/syscall.rs)、[用户运行库](../../user/src/lib.rs)，共享数字定义在 [abi](../../abi/src/lib.rs)。

## 调度与资源归属

固定表最多 8 项，每项保存状态、PID、父 PID、退出码、整数 Context、可选地址空间与文件描述符。表下标不是 PID；PID 创建时递增，不拿可重用表槽冒充同一个进程。单核轮转与时钟沿用 M2，用户页表场景启用时钟，用户浮点状态未保存。

```mermaid
stateDiagram-v2
    accTitle: 进程状态转换
    accDescr: fork 或装载建立 Ready 进程，调度使其 Running，阻塞 wait 进入 Waiting，等待完成回到 Ready，退出成为 Zombie，回收后成为 Free。
    Free --> Ready: 初始装载或 fork
    Ready --> Running: 调度选中
    Running --> Ready: yield 或定时轮转
    Running --> Waiting: WAITPID_BLOCK 等待活跃子进程
    Waiting --> Ready: 子退出后完成写回或返回错误
    Running --> Zombie: exit 或用户 fault
    Zombie --> Free: 父 wait 或孤儿回收
```

exit 立即 `take` 掉 Memory，保留 PID/parent/exit 等结果；wait 成功后才清表。父退出时子进程 parent 置 0、orphan 置 true；已退出孤儿立即清表，仍活跃的孤儿在自身 exit 时自动回收，不由初始任务收养，避免将子误设成自己的父。Waiting 父仍属于活进程，子退出时不能把它误判为已死。已在等待自己子进程的孤儿保留等待条件，后续收取结果后再退出并自动回收。P01 检查原来的孤儿路径，T17 补充等待中的孤儿与后代退出。这是小型前台工作负载的策略，不是完整 Unix init 或信号管理。

单个静态内核栈承接当前 trap；新版先在全局过渡页保存现场，切入独立内核 Sv39 后调用 Rust。wait 把 PID 与状态地址存入 `Task.waiting`，在 trap 返回边界切换用户 Context，不挂起每个任务的内核调用帧。调度器选任务前扫描等待项，结果就绪后写保存现场的 a0 并改为 Ready；没有 Ready 但仍有 Waiting 时在内核 Sv39/SIE=0 下 WFI，检查计时器 pending 后重扫。最终用户页表切换在汇编返回路径完成，见[地址空间设计](kernel-address-space.md)。输入仍轮询。多核、内核抢占或任意内核中途睡眠需要另行设计栈与同步；[阻塞等待设计](wait-blocking.md)保留该机制原始实现背景。

## 关键接口语义

| 用户接口 | 参数 | 成功 | 当前错误分支 |
| --- | --- | --- | --- |
| `fork()` | 无 | 父=子 PID；子=0 | 没有分页 Memory：ENOSYS；表满：EAGAIN；页复制失败：ENOMEM |
| `exec(command)` | UTF-8 字符串地址与字节数 | 恢复新程序，不回旧调用点 | 超长/空命令/格式错误：EINVAL；坏用户范围：EFAULT；名字不存在：ENOENT；新地址空间或读程序分配失败：ENOMEM |
| `WAITPID=260` | 子 PID，i32 写回地址 | 返回回收的 PID，并写退出码 | 无子：ECHILD；子仍活跃：EAGAIN；回收时坏写回范围：EFAULT |
| `WAITPID_BLOCK=1004` / 新 `waitpid` | 子 PID，i32 写回地址 | 已退出立即回收；否则等待后返回 PID/退出码 | 无子：ECHILD；无分页 Memory：ENOSYS；入等待前或完成写回失败：EFAULT |
| `exit(code)` | i32 退出码 | 不恢复该用户程序 | 用户库 main 返回后自动调用 |
| `getpid()` | 无 | 当前 PID | 不能据此查询任意进程 |

内核 wait 的 pid=`usize::MAX` 表示任意属于调用者的子进程；不是任意系统进程。新用户 waitpid 先调用 1004，仅收到 ENOSYS 时退回 260，在 EAGAIN 后 yield 重试；旧 ELF 直接调用 260 的行为不变。新接口先判断有无匹配子进程，再校验四字节可写范围，随后尝试回收或登记等待。回收必须先成功写退出码，再清 Zombie；完成阶段 EFAULT 唤醒父并保留子退出记录。状态码是原样 i32，没有 Unix wait 状态位编码。

fork eager copy 为每个已映射用户页申请独立 Frame，复制页面内容和权限，再复制父已前移 PC 的 Context，子 a0 置零。描述符行为见[文件设计](files.md)，和用户内存复制是不同资源问题。不会复制一条正在执行的内核调用栈。

## exec 的数据流

先从调用者 Memory copy_in 命令字节，再校验 UTF-8；使用固定缓冲区解析 argv，支持单/双引号、单引号外的反斜杠转义和空参数。第一项选 ELF，完整验证后为段和栈建立新 Memory。失败构造的临时 Memory 自动释放，原 Memory 不替换。成功后替换 Memory 和 Context，保留 PID、父子关系及当前描述符。

argc 存在 a0，argv 指针表地址在 a1；用户 `_start` 把它们传入 `main(argc,argv)`，main 返回 i32 后 exit。命令上限 255 字节，最多 16 参数；每参数上限 255 字节；拒绝未闭合引号、末尾转义和 NUL；没有环境变量、命令替换或完整 POSIX shell 语法。参数 ABI 是本项目约定。

## 证据

T10 实际执行六轮：子 fork=0 → 子内存由 55 改 99 → exec_child 返回 23 → 父 wait PID/23 → 父内存仍 55 → Frame 数恢复初始父基线。所有任务结束还断言 Frame 数零。输出顺序可能被定时切换穿插，数据与生命周期条件必须同时满足。

新增 T14 默认重复 1000 轮 fork/exec/新 wait，并逐轮比较 Frame、heap 和任务数量；T15 用固定种子 `0x5eed1234` 执行 600 次文件模型操作；T16 在 Frame 分配计数 0/4/8 处注入 fork/exec 失败，并注入读写临时缓冲区失败，比较 Frame/heap、旧内存、fd offset 和后续重试；T17 检查阻塞等待与孤儿、写回失败、空闲计时器路径。这里列出源码检查范围，实际通过记录见[验证记录](../verification.md)，不把未执行的完整回归写成通过。

[L12](../../labs/L12/README.md)观察返回值与数据复制，[L13](../../labs/L13/README.md)观察 Zombie、wait 和页回收。当前验证涵盖这些有界路径，不证明任意资源压力、并发等待、长时间 PID 分配或完整 POSIX 兼容。
