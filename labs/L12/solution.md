# L12 参考解释

fork 系统调用只由原进程进入内核一次。内核拿当前 Context 复制一份，创建独立 Memory，子 a0=0，父由 dispatch 返回子 PID 后写回 a0。二者 pc 相同并已经跨过 ecall。调度何时先运行哪一项可受定时器影响，不以相邻日志证明固定先后。

eager copy 复制每个用户物理页的数据与权限，父子 VA 保持一致，物理 Frame 分开。lifecycle 的 volatile 写/读排除把常量寄存器值误当内存重读；父 wait 后读到 55 的 assert 对应独立状态。复制代码页后执行 fence.i。

exec_child 返回 23，用户 `_start` 把 main 的返回值交给 exit。旧程序 exec 后的 return 99 只有失败时才运行；T10 要求父 wait status=23，因此不把“打印 exec”当作真正替换成功。

检查命令为 `make test CASE=T10`。六轮父子与资源恢复同时检查；它不意味着 fork 实现了 COW 或无限进程容量。
