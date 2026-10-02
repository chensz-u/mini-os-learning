# 03：库和能启动的程序

本章回答：同样是 Rust 代码，为什么基础库不需要启动汇编，而内核需要？先读第 02 章，使用 M1，命令在仓库根目录的 Linux 终端执行。

## 先运行两种检查

```sh
cargo test -p learning-core
cargo check -p learning-core --target riscv64gc-unknown-none-elf
make run CASE=T01
```

宿主测试应通过，目标检查应通过，QEMU 应显示 T01 正常结束。第一条由 Linux 测试程序调用库；第二条只检查该库在裸机目标上的编译，不运行目标代码；第三条才启动自己的内核。

## 四个词分别承担什么

| 名称 | 提供的东西 | 当前项目关系 |
| --- | --- | --- |
| `core` | 基本类型、切片、`Option`、`Result`、格式化等 | 两个 crate 都使用 |
| `alloc` | 依赖分配器的堆容器，例如 `Box`、`Vec` | M1 尚未接入 |
| `std` | 在支持的平台上整合 I/O、线程、文件等服务 | 宿主测试使用的运行环境具备这些服务 |
| `#![no_std]` | 不自动依赖标准库，改用 `core` 环境 | 库与内核都声明 |

`core` 不负责提供平台的堆分配、并发和 I/O；这些需要其他层次配合。[Rust `core` 官方文档](https://doc.rust-lang.org/core/)

`no_std` 不等于“自动成为操作系统”，也不等于“禁止所有输出”。它要求程序自己接入必要的平台支持。内核用 `core::fmt` 格式化文字，再把字符交给自己的 SBI 输出模块。

## 源码阅读路线

读根目录 [Cargo.toml](../../Cargo.toml)找到 workspace 成员；读[基础库](../../learning-core/src/lib.rs)开头的 `#![no_std]` 和 `#![forbid(unsafe_code)]`，看到它只定义类型和函数；再读[内核 main.rs](../../os/src/main.rs)的 `#![no_main]`、`global_asm!`、`rust_main` 和 `panic_handler`，接着读[链接脚本](../../os/linker.ld)的 `ENTRY(_start)`。

库交给最终程序链接和调用。内核是最终程序，必须定义机器从哪里进入、函数调用所需的栈在哪里、发生 panic 怎么处理。文件名叫 `main.rs` 并不意味着这个裸机程序会走普通 `main` 启动过程。

## 小实验与参考解释

只在练习分支中，为基础库的 `parse_i64` 加一行普通 `println!`，运行 `cargo check -p learning-core --target riscv64gc-unknown-none-elf`。预期编译失败，因为该库没有导入宿主输出设施。删掉这行并重跑。

解释题：“宿主测试成功是否证明 QEMU 内核启动成功？”参考答案：没有。测试程序提供了宿主执行环境，只验证调用到的纯逻辑；入口、链接、固件与目标 CPU 需要内核场景检查。口述：“库提供被调用的逻辑，最终程序提供启动环境。`no_std` 让依赖边界清楚，并不替我们建立栈或输出设备。”

出现目标 `core` 缺失时，按[环境说明](../environment.md)安装目标；这属于工具环境问题，不需要把库改回 `std`。

[下一章：可复现的目标环境](04-environment.md) · [返回索引](../index.md)
