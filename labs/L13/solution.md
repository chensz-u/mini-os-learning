# L13 参考解释

Zombie 保留 PID、父 PID 与 i32 退出码，已经不参与 Ready/Running 调度。当前实现 exit 立即释放 Memory 与普通描述符，因此“Zombie”不等于完整用户资源都未释放。wait 复制结果成功后清表；这是另一层回收。

如果先清表再验证/复制状态指针，EFAULT 会丢失父本来有权取得的结果，所以代码先 copy_out，再 Task::empty。无匹配子返回 ECHILD，匹配但仍运行返回 EAGAIN；用户封装只在后者 yield 重试。

T10 的初始帧数包括父的页表、代码、数据与栈；子 fork 的页和 exec 替换后的页最终释放，故每轮 wait 后应恢复 INIT_FRAMES。最后父 exit 后没有可运行任务，检查 Frame 计数为零。普通 Vec、文件缓存与 VirtIO DMA 不属于 Frame 计数，不能把这个观察扩写为完整堆泄漏证明。

检查命令为 `make test CASE=T10`。六轮是有界重复恢复验证，没有宣称长时间运行、PID 耗尽或任意并发父子树均已测过。
