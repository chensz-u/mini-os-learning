# L22　给 waitpid 加上期限

父进程在等 A 退出，A 却要等父进程发通知才能退出。另一个子进程 B 已经退出。怎样让父进程在 40 毫秒后继续工作，同时保留两份退出结果？

本实验在 ArceOS 单核 RV64 上完成。参考实现基线为 `92d458d5a568ee46ba2e003c6229aa117ca1d0af`。请在含有本实验的干净副本中练习。先按[迁移说明](../../migration/arceos/README.md)准备环境，以下命令均在仓库根目录执行。测试会创建临时盘。

## 先看失败

```sh
git status --short -- migration/arceos/src/process.rs
git apply --check labs/L22/starter.patch
git apply labs/L22/starter.patch
python3 migration/arceos/io_audit.py --case ipc
```

如果第一条命令列出自己的修改，请换一个干净副本。补丁只改 [process.rs](../../migration/arceos/src/process.rs) 的两个位置。起始代码对还没有结果的限时等待直接返回 `-110`。打开 `build/arceos/io-audit-ipc.log`，第一条用户断言应为 `assertion failed: elapsed >= SHORT`。为什么错误码对了，程序仍然失败？

## 独立实现

在 `wait` 里完成两个任务。

1. 已经可以收取的子进程优先。其余情况下，区分轮询、无限等待、期限已到和期限未到。将尚未到期的绝对纳秒值交给现有的父进程登记逻辑。使用 `now()`，重试时沿用原期限。
2. 补齐 `WAITERS[caller].wait_until` 的判断。设想刚释放进程表锁，时钟就到期了。此时任务还没进入等待队列，怎样避免它永久睡下去？

在 [reaped](../../migration/arceos/src/process.rs) 中找出父进程的槽号。若父进程在等 A，为什么回收 B 时不必叫醒它？再沿着[中断处理](../../migration/arceos/src/process/timer.rs)找到谁清除到期登记、何时通知。保持原有的状态指针校验、写回顺序和进程槽回收逻辑。不要靠循环查询时钟、固定延迟或提前删除 B 让测试通过。

## 验收

```sh
python3 migration/arceos/io_audit.py --case ipc
python3 migration/arceos/io_audit.py --case ipc --eager-fork
```

每次运行后先查看日志再启动下一次。按实际 PID 追踪 [join 测试](../../migration/arceos/apps/src/bin/map_ipc/deadline.rs)，父进程会经历以下步骤。

| 观察点 | 需要解释的结果 |
| --- | --- |
| 指定 A，B 已退出 | `elapsed_ns` 至少 40000000，`timeout=-110 status=12345 poll=-11` |
| 给 B 的状态地址无效 | 返回 `-14`。随后按任意子进程收取，仍得到 B 和 73 |
| 只剩 A，截止时间为 0 | `expired=-110 kept=73`，状态保持原值 |
| 通知 A 后再次等 A | A 观察到父进程已阻塞，退出后父进程得到 72。重复收取返回 `-10` |
| 同一槽反复限时等待 | 默认预热 1 轮、正式 8 轮，`joins=9`，每次至少 10 毫秒，结束后资源回到基线 |

再回答三个问题。子进程退出早于期限，但父进程恢复执行时已经过期，谁优先？为什么不能持有进程表锁通知等待队列？若只需要改变等待上限，为什么不应让超时顺带终止 A？

## 进阶观察：同时用满八个进程槽

```sh
python3 migration/arceos/io_audit.py --case timers
```

[等待链](../../migration/arceos/apps/src/bin/wait_tree.rs)让每个父进程只创建一个子进程。八个槽全部占用，最末进程再次 `fork` 应得到 `EAGAIN`。它先用 `TASKINFO` 确认七个父进程都在等待开始信号，然后发布绝对期限、唤醒七人。父进程改为等自己的孩子。最末进程再次确认七人已阻塞，自己也在另一个共享字上等到同一期限。

检查 `build/arceos/io-audit-timers.log`。为什么最末进程必须等到 `mask=127` 才能退出？试着推断它提前退出时，哪一位父进程可能先看到可收取的结果。日志里的 `end` 是各进程恢复执行时读到的时刻。串口按逐级收取顺序输出，不能据此推断同一时刻到期的任务按何种顺序获得 CPU。

再试一次，把 `chain` 中的期限改为 `stamp.load(Ordering::Acquire) + level * (SECOND / 10)`。在 `wait_until` 的闭包里用局部 `Cell<usize>` 计数，返回后再打印。每个父进程到期时，其他六个父进程需要重新检查条件吗？试验后撤销这两处临时修改。

## 对照与恢复

尚未编辑练习骨架时，用 `git apply -R labs/L22/starter.patch` 恢复。已经写了答案时，保留答案，与本次练习前的已提交版本比较。

```sh
git show HEAD:migration/arceos/src/process.rs | diff -u - migration/arceos/src/process.rs
```

对照[系统调用表](../../docs/design/syscalls.md)和[验证记录](../../docs/iterations/2026-12-15-word-deadlines.md)。记录两种 fork 模式的实测等待时间。时钟中断和重新调度都会引入额外等待，验收只规定下限。
