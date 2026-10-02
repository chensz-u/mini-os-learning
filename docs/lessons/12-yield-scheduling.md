# 12：用户主动让出 CPU

本章回答：两个用户任务怎样轮流推进？前置为第 10—11 章，使用 M2 `lesson-13` / `v0.2.0`，在仓库根目录的 Linux 终端运行。

## 看输出次序

```sh
make test CASE=T06
cat tests/logs/T06.log
```

应按 `A1 → B1 → A2 → B2 → A3 → B3` 出现，然后两个任务退出并完成。这里并行的是任务的进度，QEMU 设置 `-smp 1`，同一瞬间只执行一个任务。真实记录见 [m2-yield.log](../demos/m2-yield.log)。

## yield 走哪条路

[yield_a.rs](../../user/src/bin/yield_a.rs) 与 [yield_b.rs](../../user/src/bin/yield_b.rs) 每次打印后调用 `yield_now()`。[user/src/lib.rs](../../user/src/lib.rs) 发出调用号 124 的 ecall。[syscall.rs](../../os/src/syscall.rs) 返回 0；真正选择其他任务的是 [trap.rs](../../os/src/trap.rs) 对 YIELD 的判断和 [task.rs](../../os/src/task.rs) 的 `next(true)`。

调度器先把仍为 Running 的旧任务改回 Ready，从下一下标开始轮转，选中首个 Ready。普通 write 走 `next(false)`，优先继续当前任务，所以输出一次文字并不会自动让 B 运行。退出者已经是 Zombie，扫描时被跳过。轮转仅是固定任务表的选择策略，没有优先级、休眠或等待队列。

T06 没有开启时钟抢占。任务若永远不调用 yield 或 exit，就永远不主动交回 CPU；协作式调度依赖用户配合。T07 才加入定时中断。

## 动手与口述

完成 [L07](../../labs/L07/README.md) 的移除 yield 实验。预期 A 连续输出三行，B 才输出；场景仍会结束，但原 T06 顺序断言应失败。恢复后重新验证。不能把测试失败当作构建错误：该修改的目的就是改变被检查的执行顺序。

解释题：“yield 返回后为什么继续计数而不是重跑 main？”参考口述：“trap 保存了任务状态，并把 ecall 的 PC 移到下一条指令。选中 B 时恢复 B 的上下文；轮转再次选中 A 时恢复 A 已保存的上下文，因此从 yield 后面继续。循环变量所在的状态也随上下文和任务自己的栈保留下来。”

[上一章](11-trap-context.md) · [下一章](13-timer-preemption.md) · [返回索引](../index.md)
