# L11 参考解释

失败范围 0x400ffe..0x401002 的起点在实验 RW 页，后两字节落进洞，返回 -14；它专门区分整段验证与只查起点。成功范围 0x7fcfff..0x7fd001 跨两个已映射 RW 栈页，输出 OK 并返回 2，避免把拒绝所有跨页误当正确实现。

实际实现先验证 start+len 不溢出和 end 不超过 USER_END，再循环访问范围触及的每一页。`page(at)` 必须存在且 U=1；读取要求 R，写回要求 W。随后 at 推到 min(end,下一页起点)。copy_in/out 在整段验证成功后才逐字节按 Frame 地址加页内偏移访问。

write 的 fd=1/2 指向控制台，不使任意用户缓冲区合法。用户输出区间仍须全部可读。wait 写退出码，状态缓冲区须可写；错误时不能清掉 Zombie，调用者应有机会用有效地址重试。

直接读取内核入口地址产生 load page fault cause=13，trap 记录用户 fault 并终止 protect；peer 正常输出说明当前故障处理保留了调度进展。这个异常不能替代 syscall EFAULT 的断言。

检查命令为 `make test CASE=T09`，日志字段以该 worktree 为准。程序 PC 与最终物理页地址不构成本实验的固定答案。
