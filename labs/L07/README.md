# L07：少一次 yield，执行顺序怎样变化

问题：轮流输出来自调度器，还是用户主动请求？前置为第 11—12 章，基线为 `lesson-13`。starter 移除 A 的 yield，保留 B 的 yield；solution 恢复 A 的让出操作。

## 准备与运行

在 Linux 仓库根目录执行，补丁只用于独立 worktree。

```sh
REPO_DIR="$(pwd)"
LAB_DIR="$REPO_DIR/labs/L07"
git tag --list lesson-13
git worktree add --detach ../mini-os-L07 lesson-13
cd ../mini-os-L07
make test CASE=T06
git apply --check "$LAB_DIR/starter.patch"
git apply "$LAB_DIR/starter.patch"
make run CASE=T06
make test CASE=T06
```

基线按 A1、B1、A2、B2、A3、B3；starter 后按 A1、A2、A3、B1、B2、B3，仍正常结束。随后运行的测试应报顺序错误，这是实验预期。T06 未开启时钟，write 不轮转，A 只有退出后才让 B 开始。

## 源码、修复与问题

对照 `user/src/bin/yield_a.rs`、`os/src/trap.rs` 的 rotate 条件和 `os/src/task.rs` 的 next。解释三个问题：为什么 A 的每次 write 没有让 B 执行？为什么 B yield 后仍能继续自己的循环？为什么只剩 B 时 yield 不会让系统停住？

从 starter 状态应用参考修复：

```sh
git apply --check "$LAB_DIR/solution.patch"
git apply "$LAB_DIR/solution.patch"
make test CASE=T06
```

讲给老师：“T06 是协作式调度，只有 yield 和 exit 主动轮转。next 环形扫描 Ready；如果只剩当前任务，也会重新选中它。保存上下文保证重新选中时从 yield 后继续。”参考见 [solution.md](solution.md)。

## 恢复

solution 恢复基线；若没有应用 solution，核对未手动修改后反向应用 starter。仅处理自己在该 worktree 的练习变化。

```sh
git diff --exit-code
cd "$REPO_DIR"
git worktree remove ../mini-os-L07
```
