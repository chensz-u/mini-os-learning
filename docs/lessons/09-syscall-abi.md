# 09：系统调用不是普通函数调用

本章回答：用户怎样提出请求，内核怎样返回结果和拒绝错误地址？前置为第 08 章，使用 M2 `lesson-13` / `v0.2.0`，命令在仓库根目录的 Linux 终端执行。

## 运行正常与拒绝路径

```sh
make test CASE=T03
make test CASE=T04
cat tests/logs/T04.log
```

T04 应出现 `USER badsys unknown=-38 invalid=-14 overflow=-14`，没有用户 fault 或内核 panic，随后完成。它主动请求未知调用号、地址 0 和加法溢出的地址区间；内核在读取字节前返回错误。真实记录见 [m2-errors.log](../demos/m2-errors.log)。这证明这几个受控输入被拒绝，不等于任意恶意 ELF 都经过完整安全审查。

## 寄存器就是边界约定

对照 [ABI 表](../design/syscalls.md)、[abi/src/lib.rs](../../abi/src/lib.rs) 与 [user/src/lib.rs](../../user/src/lib.rs) 的 `syscall`：a7 放调用号，a0 至 a2 放三个参数，返回值写回 a0。`write(fd, bytes)` 传入整数文件描述符、切片首地址和长度，不把整个切片对象传过边界。

[trap.rs](../../os/src/trap.rs) 在 U 态 ecall（`scause=8`）之后把保存的 PC 加 4，否则 `sret` 后会重新执行同一条 ecall。它调用 [syscall.rs](../../os/src/syscall.rs) 的 `dispatch`，再把有符号返回值的位模式写入上下文 a0。用户 wrapper 按 `isize` 接收，因此看到负错误码。

M2 `write` 只接受 fd 1、2，并要求整个半开区间 `[ptr, ptr+len)` 位于当前任务槽位。`checked_add` 拒绝整数绕回，检查通过才逐字节输出；长度为零允许 `ptr` 等于槽位上界。[learning-core](../../learning-core/src/lib.rs) 只做整数区间检查，不解引用指针。这里的检查限制内核替用户读取哪些字节，尚未阻止用户指令访问别的物理区域。

## 动手与口述

完成 [L05](../../labs/L05/README.md)，分别记录调用号、参数、返回值和错误分支。保留 T04 的断言作为可重复观察，不通过删断言掩盖结果。

解释题：“-14 怎样从内核回到用户？”参考口述：“内核发现用户区间非法，返回 EFAULT=-14。trap 把返回值写入保存的 a0，恢复上下文后用户从 ecall 下一条指令继续，把 a0 当成有符号 isize。CPU 只负责切换特权状态，错误码含义由双方 ABI 约定。”

## 当前版本扩展：fd 对象与 execv

本章的 M2 测试保持历史不变。当前 v0.5 的 READ/WRITE 不再仅根据 fd 数值判断标准输出，而是先查任务 fd 表中的对象。`PIPE=1006`、`DUP2=1007`、`EXECV=1008` 是 MiniOS 自定义 ABI；其中 pipe 输出两个 `usize`。新 ABI 参数、错误优先级、阻塞返回以及 `OPEN_APPEND` 见[当前系统调用表](../design/syscalls.md#当前源码的-v05-fd-pipe-与-argv-扩展)。

exec 成功是寄存器语义的特例：trap 不把系统调用返回 0 写进新程序的 a0，而保留 `a0=argc`、`a1=argv`；exec 失败才把 errno 写回原进程。这个边界由 T32 的 execv 参数探针和 T34 的 Shell 参数测试实际执行。

[上一章](08-user-mode.md) · [下一章](10-batch-and-fault.md) · [返回索引](../index.md)
