# L04 参考解释

新增行应为 `println!("[lab] value={}", 42);`，放在静态检查成功日志之后。T01 随后输出正常结果，T02 随后触发 intentional panic；相同位置在两条路径都被执行。

Console 实现 core::fmt::Write，格式化后的字节经 SBI console putchar 输出，不依赖 Linux 标准输出。修改参数而不修改原结果标记，便于把新观察与原验收条件同时保留。

solution.patch 从 starter 的 0 改成 42，仍留下实验日志，因此恢复时需先反向应用 solution，再反向应用 starter。执行恢复后的 T01 确认原路径仍然运行。

## 交付验证范围

交付检查使用 lesson-07 的冻结基线（2536428）：starter、solution 与反向恢复均实际应用；QEMU 的 T01/T02 在 value=0 与 value=42 两个状态均通过，日志值核对一致；两次反向应用后源码按字节恢复基线。
