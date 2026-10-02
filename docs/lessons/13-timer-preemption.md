# 13：任务不配合，时钟仍然切换它

本章回答：一个不 yield 的死循环旁边，另一个任务怎样获得 CPU？前置为第 11—12 章，使用 M2 `lesson-13` / `v0.2.0`。这是 M2 最终快照；08—13 章节标签共用该里程碑源码，标签不代表六套渐进实现。

## 有边界的运行观察

```sh
make test CASE=T07
cat tests/logs/T07.log
```

应看到 `USER spin start`、`USER peer complete`、`[task] peer exit=0`、`[timer] tick=1` 至 `tick=3`、`RESULT T07 observed`。peer 与时钟消息的精确相邻位置由调度时机决定。真实记录见 [m2-preempt.log](../demos/m2-preempt.log)。测试约 3 秒后由宿主 runner 终止 QEMU：spin 没有退出，这是 `observed-live` 场景所要求的持续执行。标记只在 tick 至少为 3 且 peer 成功退出时打印一次，表示已经观察到 peer 完成与重复时钟事件，不表示全部任务结束。

若手动运行 `make run CASE=T07`，它不会自行返回。用 QEMU 的 `Ctrl+a` 后按 `x` 退出；本章演示优先使用带超时的 `make test`。

## 从定时请求到抢占

[task.rs](../../os/src/task.rs) 的 `arm_timer` 读 `rdtime` 并通过 legacy SBI ID 0 设定 `time+100000`。本项目 QEMU virt 的时基为 10 MHz，因此间隔为 10 ms；这指模拟机时间，不保证宿主墙钟严格每 10 ms 打印。T07 初始化同时开启 `sie.STIE`，用户初始上下文的 SPIE 让 `sret` 后启用 S 态中断。

[spin.rs](../../user/src/bin/spin.rs) 无限递增并且不 yield；[peer.rs](../../user/src/bin/peer.rs) 打印后返回。当 `scause` 最高位为 1、低位为 5，内核识别 S 态定时中断，`tick` 增加计数并重新设置下一次期限，然后 `next(true)` 轮转。中断不是 ecall，故保存 PC 不加 4，恢复后从被打断的位置继续。

peer 完成以后，只有 spin 为 Ready，轮转扫描仍选回它。日志只打印前三次 tick，后面的中断仍重新设定期限；三次事件是当前验收证据，并不构成长时间运行、调度公平性或浮点状态正确性的证明。

## 动手与口述

完成 [L08](../../labs/L08/README.md)，记录 spin 无 yield 的源码证据、peer 退出日志、三个 tick 与测试模式。解释题：“为什么没有 complete？”参考口述：“complete 要求没有 Ready 任务。spin 永不退出，始终还可运行。T07 要验证不配合的任务仍被时钟打断，因此测试在观察到 peer 进展和重复中断后由宿主限时停止。”

至此 M2 实现用户执行、受检查的系统调用、批处理续行、协作与时钟调度。14—21 章继续研究地址空间、进程、文件与命令行；M2 还没有这些接口。

[上一章](12-yield-scheduling.md) · [M2 演示](../demos/m2-tasks.md) · [返回索引](../index.md)
