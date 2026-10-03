# L18 参考解析

参考实现为固定基线中 task.rs 的 wait_blocking 与 complete_waits。对照 solution.patch 阅读，再用自己的话解释；不要把“能应用补丁”当独立完成。

父进入 1004 的 trap 时 PC 已跨过 ecall，用户 Context 保存于任务表。等待的 PID 条件和状态写回地址跟随父任务；Waiting 不进入 Ready 扫描。内核不会保存这个 syscall 的 Rust 调用栈，而是在未来扫描中把结果写入父 Context.a0，才改为 Ready。trap.rs 忽略等待时的占位返回值，保证恢复时看到完成结果。

exit 释放子 Memory/fd，但保存退出码和 PID 的 Zombie。reap 借用父 Memory 写回四字节，成功后才清子任务槽；EFAULT 时父恢复错误，子结果仍可再次领取。Waiting 父仍属于存活进程，不能让正在退出的子误判成无父而清掉结果。父先退出的 Waiting 子保留自身等待条件；它在亲生子退出后完成等待，随后按孤儿策略回收。

单核内核 SIE=0，检查子状态、登记条件、改 Waiting 之间没有另一个任务并发 exit，因此没有检查/睡眠间窗口。多核下不能直接沿用，应由相同锁或原子协议保护状态检查、等待入队和退出唤醒。

无 Ready 但有 Waiting 时，scheduler 留在 Bare 内核 idle；STIE 开启、SIE 关闭，WFI 后检查 sip.STIP，伪唤醒则继续等。计时事件重新设定 timer，不递归进入保存用户现场的路径；只有没有活跃或等待任务时才能执行完成关闭。脚手架已经提供这一机制，学生必须解释它与挂起父内核调用帧的区别。

T17 中 parent=1 指定等待、任意等待与 EFAULT 恢复，parent=10 等待自己的子时成为孤儿；peer 通过 TASKINFO 实测父 Waiting。最终 Frame 与实际堆用量分别回基线，但这些有界数据不是全系统无泄漏或多核正确性的证明。
