# L08 参考解释

spin 的无限循环保留有效工作并没有 yield；T07 初始化开启 S 态定时中断，SBI 每次安排下一次模拟机时钟期限。trap 保存上下文后 round-robin，peer 得到执行并通过 exit 记录 0。

tick 达到至少 3 且 peer 成功退出后仅输出一次 observed。spin 仍在 Ready/Running 状态，因此不会走没有任务的 complete 路径。test.py 预期此场景达到三秒超时，并在杀死 QEMU 后检查必需与禁止标记；非 observed-live 场景的超时仍是失败。

观测证明这个构建在该窗口内发生重复中断和 peer 进展，不能外推长期公平性、任意寄存器测试或浮点支持。M2 内核中断关闭、同步 syscall、没有挂起内核调用帧，是共享内核栈安全设计的前提。

## 交付验证范围

交付检查使用 M2 冻结基线（1c7f068）：实际 QEMU 的 T07 按 observed-live 模式通过，持续运行至三秒窗口后由 runner 终止，未声称 QEMU 正常完成。
