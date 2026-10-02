# L06：故障任务退出后继续批处理

问题：用户异常为什么没有终止整轮应用？前置为第 10—11 章，基线为 `lesson-13`。本项通过实际异常与状态图观察，不修改源码。

## 准备与运行

在 Linux 仓库根目录执行。

```sh
REPO_DIR="$(pwd)"
git tag --list lesson-13
git worktree add --detach ../mini-os-L06 lesson-13
cd ../mini-os-L06
make test CASE=T05
cat tests/logs/T05.log
cat user/src/bin/fault.rs
cat user/src/bin/breakpoint.rs
sed -n '1,110p' os/src/trap.rs
```

按顺序记录 A、fault 的 cause=2、breakpoint 的 cause=3、D、complete。故障 PC 与 stval 以自己的日志为准，不借用固定示例地址。禁止出现 KERNEL PANIC 或 USER PANIC；`[fault]` 是场景预期。

## 源码与解释题

画四项的状态：装载为 Ready，选中为 Running，正常退出或被处理的异常转为 Zombie。把 `task::next(true)` 的环形扫描画在状态图上，说明它怎样跳过不可运行项。

`unimp` 触发非法指令，`ebreak` 触发断点；M2 把这两个用户异常都处理为结束当前任务，不进入调试器。`fault.rs` 末尾的 exit(99) 不应被执行，因为异常任务不恢复。对比 kernel_fault：内核发生异常仍走 panic。

讲给老师：“异常原因来自 scause，地址信息来自 stval，续行不是忽略异常，而是结束出错任务并选下一 Ready 项。D 的输出证明后续应用获得执行。”参考见 [solution.md](solution.md)。

## 恢复

本实验不修改源码。保存自己的观察后检查 worktree 并清理。

```sh
git diff --exit-code
cd "$REPO_DIR"
git worktree remove ../mini-os-L06
```
