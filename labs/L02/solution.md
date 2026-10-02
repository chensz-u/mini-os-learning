# L02 参考解释

starter 用 `Some(value + digit)` 包装结果，看起来仍是 Option，但加法在包装前已经执行，不能拒绝溢出。输入末步得到 `9223372036854775800 + 8`，超过 i64::MAX=9223372036854775807，debug 检查直接 panic。

恢复 `value.checked_add(digit)` 后，溢出变为 None，再通过 `ok_or(ParseIntError::Overflow)?` 返回明确错误。负方向直接 `checked_sub` 使 -9223372036854775808 被接受，而 -9223372036854775809 被拒绝。空输入、只有符号、非数字和溢出是不同分支，应分别对照测试。

solution.patch 作用于 starter 状态并恢复基线；应用后执行所有 learning-core 测试。补丁适用性与真实执行的验证记录由交付检查说明，不以本解释代替你自己的测试输出。

## 交付验证范围

交付检查使用 lesson-07 的冻结基线（2536428）：starter 与 solution 均经过 git apply --check 和实际应用；starter 出现预期的加法 overflow，solution 后 cargo test -p learning-core 通过，源码按字节恢复基线。
