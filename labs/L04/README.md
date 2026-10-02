# L04：把值打印在正确的启动位置

问题：怎样判断自己的 Rust 代码真的执行了？前置为第 06—07 章，基线为 `lesson-07`。starter 在静态检查后加入 `[lab] value=0`，目标改成 42；solution 给出这一行的修复。

## 准备与运行

在 Linux 仓库根目录执行。

```sh
REPO_DIR="$(pwd)"
LAB_DIR="$REPO_DIR/labs/L04"
git tag --list lesson-07
git worktree add --detach ../mini-os-L04 lesson-07
cd ../mini-os-L04
git apply --check "$LAB_DIR/starter.patch"
git apply "$LAB_DIR/starter.patch"
make run CASE=T01
make test CASE=T02
```

观察自己的 `[lab] value=0` 出现在 `static init ok` 后，T01 的结果标记前；T02 中它出现在受控 panic 前。固件的 OpenSBI 输出不是自己的日志。记录日志的相对顺序，不固定栈地址。

## 源码、修复与问题

沿 `os/src/main.rs` → `console.rs` → `sbi.rs` 读日志路径。把新增行的参数改为 42；或者从原 starter 状态应用参考修复：

```sh
git apply --check "$LAB_DIR/solution.patch"
git apply "$LAB_DIR/solution.patch"
make run CASE=T01
make test CASE=T01
make test CASE=T02
```

预期出现 `[lab] value=42` 且原场景断言仍通过。解释题：为什么增加一行日志不应该改 `RESULT` 验收标记？讲给老师：“日志用于说明自己新增代码的位置，原验收标记仍承担机器检查约定。格式化由 core 完成，字节通过内核 Console 和 SBI 送到模拟设备。”见 [solution.md](solution.md)。

## 恢复

从已经应用 solution 的状态依次撤销两个实验补丁；若手动修改，先把新增行恢复为 solution 的样子再检查补丁。未应用 solution 时只撤销 starter。

```sh
git apply -R --check "$LAB_DIR/solution.patch"
git apply -R "$LAB_DIR/solution.patch"
git apply -R "$LAB_DIR/starter.patch"
git diff --exit-code
make test CASE=T01
cd "$REPO_DIR"
git worktree remove ../mini-os-L04
```
