# M2 系统调用与 trap 约定

这份表描述 M2 `lesson-13` / `v0.2.0` 的实际实现，来源为 [mini_abi](../../abi/src/lib.rs)、[用户 wrapper](../../user/src/lib.rs)、[trap handler](../../os/src/trap.rs) 和 [dispatch](../../os/src/syscall.rs)。后续版本扩展接口时应查对应版本源码。

## 请求与返回

用户在 U 态执行 `ecall`：a7 是调用号，a0 至 a2 是三个 `usize` 参数，返回值为 a0 的 `isize` 位模式。指针在 M2 中是用户 ELF 物理槽位内的整数地址。trap 保存寄存器，处理 U 态 ecall 后将 `sepc` 加 4；只有 YIELD、EXIT 主动轮转，其他调用继续当前任务。

| 名称 / 调用号 | a0、a1、a2 | 返回与行为 |
| --- | --- | --- |
| WRITE / 64 | fd、ptr、len | fd 只接受 1、2；成功输出全部字节并返回 len；非法 fd 返回 EBADF=-9；区间非法或整数溢出返回 EFAULT=-14 |
| EXIT / 93 | code、0、0 | code 记录为 i32，当前任务变为 Zombie 并调度；成功的用户任务不再续行 |
| YIELD / 124 | 0、0、0 | 返回 0，当前任务变为 Ready，环形选择下一 Ready 项 |
| GETPID / 172 | 0、0、0 | 返回当前槽位下标加 1；M2 内没有动态进程身份分配 |
| 未实现编号 | 按调用方传入 | ENOSYS=-38；当前任务继续 |

`abi` 中已经声明的 READ、FORK、EXEC、WAITPID、OPEN、CLOSE、SHUTDOWN 在 M2 的 dispatch 中没有实现，调用它们也返回 ENOSYS。常量存在不代表接口已交付。fd 1、2 都直接输出到 SBI，没有文件对象、输入或重定向。

## 指针检查与版本边界

`checked_user_range(ptr, len, base, base+0x40000)` 检查半开区间，先用 checked_add 拒绝加法绕回，再核对上下界。零长度在边界上合法；函数本身不读取内存。dispatch 通过检查后才逐字节读取，再通过 SBI 输出。T04 通过未知号、空地址和溢出区间验证拒绝分支。

应用表最多 8 项，每项物理槽位 `0x81000000 + i×0x40000`。ELF 被信任并来自仓库构建，M2 仅实现加载所需字段与段范围断言，不应把它用于任意外部不可信 ELF。M2 没有启用 Sv39 或跨页虚拟地址翻译，当前槽位检查也不是用户指令的硬件内存隔离。

## 上下文与内核栈

`Context` 按 C 布局包含 `x[32]`、status、pc，共 272 字节。汇编保存 31 个可变整数寄存器；x0 恒为零。status 偏移 256、pc 偏移 264；浮点寄存器不属于当前支持范围。

所有任务共用启动栈，成立条件是单核、进入 S 态后内核中断关闭、系统调用同步完成、没有挂起的内核调用帧。trap 把上下文复制到静态任务表，调度器返回下一个上下文地址，当前 Rust 调用栈退出后才恢复并返回用户。加入阻塞调用或内核抢占时必须复核这一设计。

用户异常码 0、1、2、3、4、5、6、7、12、13、15 被处理为当前任务 Zombie、exit=-11；内核 trap 则 panic。定时中断为 `(1<<63)|5`，只在 T07 初始化开启，每次按模拟机时基重新设定 10 ms 期限；中断续行不增加 PC。

上面的同步调用与栈条件描述 M2 历史快照。当前源码新增的 wait 在 syscall 边界登记延迟返回，仍不保存或恢复任务各自的内核调用栈；设计与旧章的区别见[阻塞等待](wait-blocking.md)。

## 复核命令

```sh
make test CASE=T03
make test CASE=T04
make test CASE=T05
make test CASE=T06
make test CASE=T07
```

T03—T06 要求 QEMU 正常退出。T07 要求 spin 持续运行、peer 完成、三次时钟事件并在 3 秒观察窗口后由 runner 终止；`RESULT T07 observed` 不表示任务已全部结束。完整规则在 [cases.json](../../tests/cases.json)。

## v0.4 的只读检查接口

前述表仍用于 M2 快照。当前新增 READDIR=1001（起始目录索引、FileInfo 写回指针、最多 64 项），TASKINFO=1002（起始任务槽、TaskInfo 指针、最多 8 项），MEMINFO=1003（MemoryInfo 写回指针、0、0）。前两项返回实际数量，MEMINFO 成功为 0；容量超限 EINVAL，整个输出范围不可写 EFAULT，无分页地址空间 ENOSYS。

TASKINFO 的起始值是物理槽，不是压紧后的任务行索引；Free 槽被跳过，因此不能简单用 `start += 返回数量` 分页。当前 `ps` 一次查询全部八个槽。接口没有返回下一槽游标，调用者应使用全量查询；未来另设计游标接口时需保持当前 ABI。

RISC-V64 的 FileInfo 是 32 字节名字及 usize 大小，共 40 字节；TaskInfo 是 PID、parent、state 及 32 字节名字，共 56 字节；MemoryInfo 是 total、used、frames、max_tasks，共 32 字节。实现逐字段写入初始化的字节数组，不复制结构体填充字节。定义以 [abi](../../abi/src/lib.rs) 和 [dispatch](../../os/src/syscall.rs) 为准，体验见 [v0.4 使用说明](../updates-v04.md)。

## 当前源码新增阻塞等待

`WAITPID_BLOCK=1004` 使用 a0=子 PID（`usize::MAX` 表示任意自己的子进程）、a1=i32 状态写回地址、a2=0。无匹配子进程返回 ECHILD；有子但调用者没有分页 Memory 返回 ENOSYS；状态范围不可写返回 EFAULT。匹配 Zombie 立即写回并回收；子仍活跃时登记 `Task.waiting`、转为 Waiting，用户暂不返回。

trap 已把 PC 前移四字节，Waiting 分支不把内核内部占位返回值 0 写入 a0。`next` 每次选择 Ready 前执行完成扫描；成功时先写退出码、再清子表项，最后把 PID 写入父保存的 a0，清等待条件并转 Ready。写回 EFAULT 时父收到错误，但 Zombie 仍在，供后续有效 wait 收取。详细时序见[阻塞等待设计](wait-blocking.md)。

`WAITPID=260` 的非阻塞 ABI 保持原样，子仍活跃返回 EAGAIN。新用户 wrapper 仅在 1004 返回 ENOSYS 时退回旧号加 yield 循环；旧应用和新内核仍按原来的 260 交互。TASKINFO 新增 `TASK_WAITING=4`，原来的 Ready=1、Running=2、Zombie=3 不变，三个检查结构仍分别为 40、56、32 字节。内部 `Task` 新增字段不属于用户结构体 ABI。
