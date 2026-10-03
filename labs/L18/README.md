# L18：独立实现阻塞 waitpid

前置：第 11、13、17 章、L12/L13。固定本地基线为 `ba2795a6fc7d530c0dd1b60c818de92618eb3846`，它是本轮本地源码提交，尚未推送或发布；不要拿 v0.4.1 或 lesson-17 代替。旧标签均保留。本实验删除等待登记与完成两段实现，保留 Context、reap、调度器 idle 作为脚手架，要求学生独立补齐状态机，不需要复写页表或 VirtIO。

在本地完整仓库的 Linux 终端保存实验路径，创建一次性练习副本。使用单任务、低优先级，练习 Cargo target 与原仓库分开：

```sh
LAB_DIR="$(pwd)/labs/L18"
WORK_DIR="$(mktemp -d /tmp/minios-L18-practice-XXXXXX)"
git clone --no-hardlinks --no-checkout . "$WORK_DIR/source"
cd "$WORK_DIR/source"
git checkout --detach ba2795a6fc7d530c0dd1b60c818de92618eb3846
export CARGO_BUILD_JOBS=1 CARGO_TARGET_DIR="$WORK_DIR/target"
nice -n 19 make test CASE=T17
git apply --check "$LAB_DIR/starter.patch"
git apply "$LAB_DIR/starter.patch"
nice -n 19 make test CASE=T17
```

基线应成功。starter 应在第一次无子等待断言失败：实际 ENOSYS=-38，预期 ECHILD=-10；这是目标程序运行失败，不是编译错误。保留 `tests/logs/T17.log`。随后在 `os/src/task.rs` 实现 `wait_blocking` 与 `complete_waits`，不能以用户循环、无限 yield 或清掉 Zombie 来蒙混测试。

wait_blocking 先判断匹配子是否存在，再检查 4 字节可写状态范围；调用已有 reap，子已退出则同步返回。只有 EAGAIN 才保存 PID/状态地址并进入 Waiting；占位结果不应恢复给用户。complete_waits 扫描 Waiting；子未退出不唤醒；退出后完成写回，成功才清子槽，错误保留结果并唤醒父返回 EFAULT。ABI 260 保持非阻塞，新 1004 才使用此状态机。

记录指定子与任意子、已退出子、无子、坏状态地址、迟写失败及重试、无关 peer、等待孤儿、idle 和最终资源指标。必须看到 parent=10 的 parked/resumed 配对，以及 `waiting-orphan=ok descendant=71`；不能仅凭出现 complete 判定完成。T17 的全等待状态来自测试专用计时事件，正常子等待树仍有可运行叶子；它不证明串口已经支持阻塞。

口述并画出以下关系：等待条件属于谁，exit 与 reap 分别释放什么资源，单核 SIE 关闭为什么避免检查/入睡之间丢失唤醒，失败写回为什么保留 Zombie，全部 Waiting 为什么不能关闭系统，共享内核栈为什么没有保存待续执行的父调用帧。说明多核下这些前提为何需要重新设计。参见[阻塞等待设计](../../docs/design/wait-blocking.md)与[参考解析](solution.md)。

未经手改的 starter 可直接恢复参考实现；自己实现过时先保存 diff，不能盲套补丁覆盖学习代码：

```sh
git apply --check "$LAB_DIR/solution.patch"
git apply "$LAB_DIR/solution.patch"
nice -n 19 make test CASE=T17
git diff --exit-code
```

完整仓库另提供 `python3 scripts/check_lab18.py`，自动使用临时本地副本运行基线、starter 预期运行失败、solution 成功，并核对源码恢复。它不接触手动磁盘，日志为 `tests/logs/L18-*.log`。学生实际试用尚未开展，参见[试用方案](../../docs/student-trial-plan.md)。
