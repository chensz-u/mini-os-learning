# L07 参考解释

starter 中 A 每次输出后没有 YIELD，普通 write 的 trap 返回 `next(false)`，继续当前任务。A 打完三行并 exit 后，B 才获得执行；B 的 yield 会从下一项扫描，但 A 已经 Zombie，最终又选中仍 Ready 的 B。

恢复 `mini_user::yield_now();` 后，A 的请求使 next(true) 从 B 起扫描；B 的请求又选 A。上下文包括 PC、整数寄存器和用户 sp，ecall 后 PC 加 4，所以不会重跑整个用户入口。

恢复后 make test CASE=T06 同时检查运行完成与输出顺序。运行能结束不代表交替行为正确。solution.patch 从 starter 状态恢复源码，可用 git diff 确认基线一致。

## 交付验证范围

交付检查使用 M2 冻结基线（1c7f068，lesson-13 的实现来源）：两份补丁经过 git apply --check 与实际应用；starter 的实际 QEMU 输出为 A1/A2/A3/B1/B2/B3，T06 产生预期顺序失败；solution 后 T06 通过，源码按字节恢复基线。
