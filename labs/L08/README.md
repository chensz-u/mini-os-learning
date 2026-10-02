# L08：不 yield 的任务旁边仍有进展

问题：抢占证据与“任务全部结束”有什么区别？前置为第 13 章，基线为 `lesson-13`。本项使用带观察窗口的真实 QEMU 场景，不修改源码。

## 准备与运行

在 Linux 仓库根目录执行。

```sh
REPO_DIR="$(pwd)"
git tag --list lesson-13
git worktree add --detach ../mini-os-L08 lesson-13
cd ../mini-os-L08
make test CASE=T07
cat tests/logs/T07.log
cat user/src/bin/spin.rs
cat user/src/bin/peer.rs
sed -n '120,190p' os/src/task.rs
cat tests/cases.json
```

记录 spin start、peer complete、peer exit=0、tick=1/2/3、observed 与宿主返回提示符。测试约三秒后由 runner 终止 QEMU，不是 spin 退出。spin 的代码没有 yield；三个 tick 显示重复定时事件，peer 的正常退出显示其他任务进展。

## 源码与解释题

对照 `arm_timer`、`tick`、trap 定时分支与 `scripts/test.py` 的 observed-live。计算模拟机 10 MHz 时基下 100000 个 tick 对应 10 ms；不要把终端日志时间当成精确宿主周期。

说明 observed 门槛：ticks 至少 3、peer 为 Zombie 且 exit=0，只打印一次。只有 spin 还可运行时，调度器会选回 spin，后面的中断仍重新设定，但日志不再打印 tick。测试为何必须发生超时？它同时需要验证 spin 没有提前完成。

讲给老师：“时钟 trap 打断了不配合的用户代码，使 peer 获得执行。观察窗口内看到目标后由宿主停止测试，所以证据是抢占与持续执行，不是全任务正常结束或长期公平性。”参考见 [solution.md](solution.md)。

## 恢复

本项不改源码，测试自动停止 QEMU。若选择 `make run CASE=T07`，用 `Ctrl+a` 后按 `x` 退出，再回到 Linux 提示符执行清理。

```sh
git diff --exit-code
cd "$REPO_DIR"
git worktree remove ../mini-os-L08
```
