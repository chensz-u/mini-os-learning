# L06 参考解释

T05 应用表是 batch_a、fault、breakpoint、batch_d。A 返回后通过 exit 成为 Zombie；fault 的非法指令 cause=2 与 breakpoint 的断点 cause=3 都在用户 trap 的受处理异常集合内，被记为 Zombie、exit=-11。它们不回到异常后的用户指令。

next 从当前项之后扫描，直到找到 Ready，因此 D 继续打印并正常退出。没有 Ready 时内核输出 complete 再通过 SBI 关机。Zombie 此时只是固定表中的结束状态，没有 waitpid 或动态资源回收。

T05 实际展示两个受控异常，并不证明全部异常都恢复、硬件内存隔离或外部 ELF 安全。内核异常走 kernel_fault；未识别的用户 trap 也会触发诊断 panic。

## 交付验证范围

交付检查使用 M2 冻结基线（1c7f068）：实际 QEMU 的 T05 通过，包含非法指令、断点与 D 续行顺序断言。
