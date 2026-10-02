# 02：刚好够用的 Rust

本章回答：函数遇到空输入、空队列和容量不足时，怎样把结果交给调用者？先读第 01 章，使用 M1，已安装项目的 Linux 工具链。命令在仓库根目录执行。

## 从返回一个数到返回两种情况

C 函数经常返回状态码，再通过参数交出数据。Rust 用 `Result<T, E>` 把成功值 `Ok(T)` 和错误 `Err(E)` 写入类型；`Option<T>` 描述有值 `Some(T)` 或无值 `None`。调用者必须根据情形决定下一步。

[基础库](../../learning-core/src/lib.rs)的 `parse_i64` 输入借用的 `&str`，读字符而不取得文本所有权。字符串为空返回 `Empty`，存在非十进制字符返回 `InvalidDigit`，超出 `i64` 范围返回 `Overflow`。解析函数没有输出日志，调用者决定怎么向用户解释错误。

```rust
match parse_i64("+42") {
    Ok(value) => { /* 使用 42 */ }
    Err(error) => { /* 处理失败 */ }
}
```

`FixedQueue::push(&mut self, value)` 通过可变借用修改同一个队列；`pop` 返回 `Option<i32>`，空队列并没有有效元素可交出。所有权与借用约束对象的使用方式，错误返回约定操作结果，两者解决不同问题。

## 运行和读源码

```sh
cargo test -p learning-core parses_signed_decimal_values
cargo test -p learning-core rejects_non_decimal_input
cargo test -p learning-core rejects_values_outside_i64
cargo test -p learning-core full_queue_does_not_overwrite_items
```

四组测试应通过。按 `ParseIntError` → `parse_i64` → `checked_mul` / `checked_add` / `checked_sub` 的顺序阅读，再到[测试文件](../../learning-core/tests/core_behaviors.rs)核对输入。累积负数直接使用减法，从而支持 `i64::MIN`；把最小负数先变为对应的正数会超出 `i64` 最大值。

## Box 与当前阶段

`Box<T>` 表示拥有一个堆对象。此时只需分清“拥有”与“借用”：拥有者负责对象的生存期，借用者在约束范围内访问对象。M1 内核尚无堆分配器，不能把普通 `std` 程序的 `Box::new` 直接搬进内核就期待分配成功。

## 最小改动实验

在练习分支中，把 `rejects_non_decimal_input` 中的一个输入改为 `"+7"`，先预测断言会怎样，再运行相同测试。它应失败：该字符串合法，函数返回 `Ok(7)`，原断言仍期望错误。恢复原输入并重跑，测试应通过。

解释题：“解析非法输入是否必须 panic？”参考答案：不用。错误是约定的返回情形，`Result` 让调用者选择提示、重试或退出。演示时说：“我通过类型把成功值和失败原因区分开，借用文本读取字符，检查算术溢出。非法输入返回错误，不靠机器碰巧没崩来判断。”

若命令运行 0 个测试，先核对测试名拼写；筛选为空不能当作该功能通过。本章只涉及纯逻辑，后续系统调用还要检查真正的内存访问权限。

[下一章：库和能启动的程序](03-library-and-kernel.md) · [返回索引](../index.md)
