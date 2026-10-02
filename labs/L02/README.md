# L02：十进制解析为什么要检查溢出

问题：输入都是数字，解析结果为什么仍可能错误？前置为第 02—03 章、`Result` 与整数范围。基线为 `lesson-07`。starter 把正数累积的一次 checked_add 改为普通加法；solution 恢复检查。

## 准备与运行

在包含本实验的仓库根目录、Linux 终端执行。补丁只应用于独立 worktree。

```sh
REPO_DIR="$(pwd)"
LAB_DIR="$REPO_DIR/labs/L02"
git tag --list lesson-07
git worktree add --detach ../mini-os-L02 lesson-07
cd ../mini-os-L02
cargo test -p learning-core
git apply --check "$LAB_DIR/starter.patch"
git apply "$LAB_DIR/starter.patch"
cargo test -p learning-core rejects_values_outside_i64 -- --nocapture
```

基线测试通过；starter 后应因 debug 测试中的加法溢出而失败。记录首条 overflow 错误，不把这次预期失败当成环境错误。不要用 release 模式绕过问题：普通整数运算的溢出表现随检查配置不同，解析器应明确返回 Overflow。

## 阅读、修复与问题

阅读 `learning-core/src/lib.rs` 的 `parse_i64` 和 `learning-core/tests/core_behaviors.rs` 中边界测试。逐步算 `9223372036854775808` 的末次乘十与加八，判断在哪一步超出 i64。再解释负数为什么直接 checked_sub，而不是先解析绝对值后取负：i64::MIN 的绝对值无法用正 i64 表示。

参考修复在 starter 状态应用：

```sh
git apply --check "$LAB_DIR/solution.patch"
git apply "$LAB_DIR/solution.patch"
cargo test -p learning-core
```

讲给老师：“合法字符不等于合法数值。checked_mul 和 checked_add/checked_sub 把范围错误转成 Result；用负方向累积才覆盖最小负数。”见 [solution.md](solution.md)。

## 恢复

solution 恢复到原基线。若自行编辑修复，比较 `git diff`，仅恢复自己在此 worktree 的实验改动。未完成时用 `git apply -R "$LAB_DIR/starter.patch"` 撤销原 starter；有手动修改时先核对再撤销。

```sh
git diff --exit-code
cd "$REPO_DIR"
git worktree remove ../mini-os-L02
```
