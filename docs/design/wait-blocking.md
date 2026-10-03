# 系统调用边界上的阻塞 wait

该设计描述当前源码的新增能力；`v0.3.0`、`v0.4.1` 和已有 lesson 标签保留原有等待行为。源码依据为 [task.rs](../../os/src/task.rs)、[trap.rs](../../os/src/trap.rs)、[用户库](../../user/src/lib.rs)、[ABI](../../abi/src/lib.rs)；验证场景为 [waitcheck](../../user/src/bin/waitcheck.rs) 与 [cases.json](../../tests/cases.json)。

## 解决什么问题

旧 `WAITPID=260` 在子仍活跃时返回 EAGAIN，用户 waitpid 每次 yield 后重新 ecall。新调用 `WAITPID_BLOCK=1004` 把“等哪个子、结果写到哪里”登记在任务表，让父暂时退出可运行集合，其他 Ready 任务继续执行，子结果就绪后恢复一次用户返回。该范围只有等待子进程，不包含阻塞 stdin、任意设备等待或完整 POSIX wait。

## 为什么采用这个方案

每任务内核栈、内核上下文切换与等待队列支持在更多位置睡眠，但会同时改变 trap 汇编、栈所有权、锁规则和调度接口。本次选择在已有 syscall 边界保存用户 Context，用最多八项的扫描完成等待。固定表使扫描成本有界，也不为每次等待分配堆内存；代价是睡眠仅限已明确处理的 syscall 边界。

旧号 260 保持非阻塞，避免旧 ELF 对 EAGAIN 的判断失效。新用户 wrapper 先调用 1004，只有 ENOSYS 才执行旧号加 yield 循环。该兼容仅针对 wait；旧内核仍不具备其他新接口。

## 机制与数据流

1004 先查匹配的直接子进程，无子返回 ECHILD；随后检查调用者 Memory 和四字节可写状态范围，分别返回 ENOSYS、EFAULT。已有匹配 Zombie 时同步回收；其余情况把 PID/状态地址存入 `Task.waiting: Option<WaitCondition>` 并从 Running 转 Waiting。PID=`usize::MAX` 匹配任意自己的子进程。

trap 进入时已保存完整整数 Context，ecall 的 PC 已加四。登记等待后的返回 0 只供内核控制流使用；trap 看到 Waiting 时跳过常规 a0 写入。调度器 `next` 在每轮选择 Ready 前调用 `complete_waits`：仍为 EAGAIN 的等待继续保留，其他结果写入父保存 Context 的 a0，清等待条件并置 Ready。恢复的是 ecall 后的用户指令，不是先前的 Rust 函数栈。

回收遵守“先写后清”：`reap` 使用调用者 Memory 将子 exit 的四字节写到用户地址，成功后才清子表项。完成阶段 EFAULT 会唤醒父并保留 Zombie，父随后用有效地址重试仍能取得同一 PID/退出码。入等待前的校验不能代替完成阶段 copy_out 检查。

Waiting 父在子退出时仍算活进程。父先退出时，其子 parent=0、orphan=true；已是 Zombie 的孤儿立即清表，活跃孤儿在自身 exit 时自动回收。如果孤儿正在等自己的子，等待条件保留；后代仍以该孤儿的 PID 为 parent，结果照常交付。孤儿身份不等于 Waiting 结束。

## 工程落地与空闲路径

单 hart、内核 SIE=0 保证“检查子状态、登记 Waiting、进入调度扫描”之间不会被另一用户任务插入执行；子退出后的下一次调度仍会扫描等待条件。因此当前模型没有检查与入睡之间丢掉退出事件的窗口。该论证不适用于多核或内核抢占。

没有 Ready 但仍有 Waiting 时，调度器不报告全任务完成，而是切到 Bare，设置下一次计时器期限并启用 `sie.STIE`，在 SIE=0 下执行 WFI。WFI 返回后检查 `sip.STIP`，无计时器 pending 就继续 WFI；有 pending 时执行 tick、重新设置期限并重扫。这里保留的是当前调度器的单个调用链，没有每任务挂起的内核栈，也没有开启 S 态嵌套中断。

[RISC-V 特权规范的 WFI 小节](https://docs.riscv.org/reference/isa/priv/machine.html)规定：全局 SIE/MIE 关闭不阻止 WFI 因局部使能的 pending 中断恢复；单独的中断使能仍影响唤醒。实现也允许 WFI 因其他原因恢复，甚至视作 NOP。故本实现保留 STIE 并检查 STIP，不能把一次 WFI 返回直接视为等待条件完成。平台仍需允许 S 态 WFI，并提供本项目使用的 OpenSBI 计时器。

用户 ABI 仅增加调用号和 `TASK_WAITING=4`。Ready=1、Running=2、Zombie=3 不变，RV64 FileInfo/TaskInfo/MemoryInfo 仍为 40/56/32 字节，Context 仍为 272 字节；内部 Task 字段变化不对外暴露。

## 如何验证

T17 覆盖已退出子、无子、活跃子上的坏指针、旧号 EAGAIN、指定子和任意子阻塞、同伴推进与 TASKINFO 观察 Waiting。测试专用写回钩子制造完成阶段 EFAULT，下一次有效 wait 检查 Zombie 保留；嵌套父子场景检查等待中的孤儿与后代退出。末尾比较 Frame/heap 基线。

当唯一剩余任务经测试专用计时器钩子进入 Waiting 时，T17 检查真实 WFI 空闲路径和计时器恢复。这个钩子不在 shell/普通构建中提供，不代表普通 wait 会被计时器无条件唤醒；正常 wait 仍取决于子退出。执行命令为 `make test CASE=T17`，逐次运行证据应查[验证记录](../verification.md)，本设计文档不声称尚未执行的完整套件通过。

## 风险与边界

没有 Ready 的等待链若没有未来事件仍可能长期等待；计时器仅让调度器检查条件，不凭空完成子进程。当前没有超时、取消、信号、进程线程并发或 PID 长期溢出处理。Waiting 的用户 Memory 必须保持到结果写回；未来增添共享地址空间、外部销毁任务或多核时需重新核对引用与同步。直接保留旧号提供兼容降级，但用户对 EFAULT、ECHILD 等错误仍需显式处理。
