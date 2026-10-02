# L16：给命令参数加上引号

前置为第 20 章；基线 `v0.4.0`。这次亲手补一个状态转换，证明带空格的文字进入一个 argv 参数。

在 Linux 原仓库根执行。LAB_DIR 指向完整实验文件；WORK_DIR 是独立练习目录。

```sh
LAB_DIR="$(pwd)/labs/L16"
WORK_DIR="$(pwd)/../mini-os-L16"
git worktree add --detach "$WORK_DIR" v0.4.0
cd "$WORK_DIR"
cargo test --locked -p learning-core --test command
git apply --check "$LAB_DIR/starter.patch"
git apply "$LAB_DIR/starter.patch"
cargo test --locked -p learning-core --test command
```

最后一条命令应失败：`quoted_utf8_escaped_and_empty_arguments` 中的“你好 world”被拆开，未闭合引号检查也不再正确。记录实际参数数组与期望数组；不要只写“测试失败”。

打开 `learning-core/src/command.rs`，在进入单/双引号时保存匹配的引号字节；结束引号时清零状态。补完后重跑测试，解释为什么不能把所有空白都直接 split。再启动 shell，执行 `writefile note.txt "hello world"` 和 `cat note.txt`。

如果希望先核对参考实现，从未经手改的 starter 状态执行：

```sh
git apply --check "$LAB_DIR/solution.patch"
git apply "$LAB_DIR/solution.patch"
cargo test --locked -p learning-core --test command
git diff --exit-code
```

自己修改过时，先查看 diff，再逐行核对 [solution.md](solution.md)，不要强行套补丁或还原其他改动。保留练习后回到原仓库，用 `git worktree remove "$WORK_DIR"` 移除干净练习目录。
