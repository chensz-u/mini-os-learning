# 08：让内核运行一个用户程序

本章回答：内核怎样把 CPU 交给用户程序，又怎样收回来？前置知识是第 05—07 章的入口、栈与 SBI。使用 M2 `lesson-13` 或 `v0.2.0` 快照，在仓库根目录的 Linux/WSL2 终端执行；核对标签存在后再切换。

## 先看到用户代码执行

```sh
make test CASE=T03
cat tests/logs/T03.log
riscv64-linux-gnu-readelf -h build/apps/hello
```

应看到 `USER hello sum=30`、`[task] hello exit=7`、`RESULT T03 complete`，然后 QEMU 退出。ELF 入口由构建产物给出，本场景第一个应用链接到 `0x81000000` 所在槽位。真实记录见 [m2-user.log](../demos/m2-user.log)。用户程序打印求和结果并返回 7，`_start` 把这个返回值交给 `exit` 系统调用；内核记录的退出码不是 Linux 命令本身的退出码。

## 从 ELF 到 U 态

读 [build.py](../../scripts/build.py) 的 T03 应用列表、[user/build.rs](../../user/build.rs) 的 `USER_BASE`，再读 [task.rs](../../os/src/task.rs) 的 `load`、`init`。构建时生成用户 ELF，内核把其 `PT_LOAD` 段复制到指定物理地址。每个槽位为 `0x40000` 字节，顶部预留 16 KiB 给用户栈；整个槽位先清零，再复制文件字节，因此 BSS 获得零初值。

初始 `Context` 的 `pc` 是 ELF 入口，`x[2]` 是用户栈顶，`status` 的 SPP 位为零、SPIE 位为一。[trap.S](../../os/src/trap.S) 的 `enter_user` 恢复这些值并执行 `sret`，CPU 从 S 态进入 U 态。[user/src/lib.rs](../../user/src/lib.rs) 的 `_start` 调用用户 `main`；它是独立程序入口，不是内核直接调用的普通 Rust 函数。

用户输出执行 `ecall`，经 `stvec` 进入 S 态 trap；内核为 SBI 输出执行的 `ecall` 则进入固件。两次指令名字相同，调用方的特权级与接收方不同。M2 采用固定物理槽位且没有开启 Sv39，U 态执行与硬件地址空间隔离是两个不同的进度节点。

## 动手与口述

完成 [L05](../../labs/L05/README.md)，追踪用户 `println!` 到 `write` 的参数。暂不改 ELF 地址：链接地址、加载槽位和初始 PC 必须一起匹配。

解释题：“为什么 `main` 返回 7 后，终端还能显示任务完成？”参考口述：“用户入口把返回值传给 exit，ecall 让内核标记任务结束。没有剩余 Ready 任务时，内核输出完成标记并通过 SBI 关机。用户程序没有直接关闭模拟器。”

[上一章](07-console-and-panic.md) · [下一章](09-syscall-abi.md) · [返回索引](../index.md)
