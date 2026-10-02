# 06：CPU 怎样进入第一段 Rust 代码

本章回答：为什么不能在机器入口处直接写一个普通 Rust 函数？先读第 05 章，使用 M1；需要 `gdb-multiarch`，所有命令在仓库根目录的 Linux 终端执行。

## 启动顺序

[entry.S](../../os/src/entry.S)的 `_start` 先执行 `la sp, boot_stack_top`，再 `call rust_main`。Rust 函数的编译器生成代码可能保存寄存器、建立栈帧；在进入它之前必须有有效栈。`call` 会设置返回地址，但不会自动为我们找一块启动栈。

[main.rs](../../os/src/main.rs)的 `rust_main` 清零 `[sbss, ebss)`，随后输出启动信息，并检查 `ZERO_PROBE == 0` 和 `DATA_PROBE == 0x1234`。链接脚本把启动栈放在独立 `.stack` 段，清零区间排除它；因为此时 Rust 函数已经在使用这段栈。

```mermaid
flowchart TB
    accTitle: M1 启动过程
    accDescr: 固件跳到入口，入口设置栈，Rust 清零 BSS 并检查静态数据，之后输出结果或受控 panic。
    firmware[OpenSBI] --> entry[_start：设置 sp]
    entry --> rust[rust_main]
    rust --> bss[清零 sbss 到 ebss]
    bss --> probe[检查零初值与非零初值]
    probe --> result[输出结果并关机 / T02 panic]
```

## 用 GDB 观察

终端 A 执行：

```sh
make debug CASE=T01
```

QEMU 应等待调试器，暂时没有正常启动日志。在终端 B 的相同仓库目录执行：

```sh
gdb-multiarch build/kernel.elf
```

在 GDB 提示符输入：

```text
target remote :1234
break *_start
continue
x/4i $pc
break *rust_main
continue
info registers sp pc
set language c
p/x (unsigned long)&boot_stack_bottom
p/x (unsigned long)&boot_stack_top
continue
quit
```

`set language c` 只切换 GDB 的表达式解析器，让下面两条 C 类型转换能执行；不改变内核。GDB 若提示当前语言与 Rust 帧不匹配，这是该设置的提示。

第一次断点应到 `_start`，地址为 `0x80200000`；第二次到 Rust 函数第一条指令，`sp` 应已设置为栈顶。原始 M1 栈底 `0x80205000`、栈顶 `0x80215000`，共 64 KiB。进入函数栈帧后 `sp` 可能向低地址移动，要按断点位置解释观察结果。结束运行后模拟器关机，GDB 可能报告远端连接关闭。

## 最小改动与解释题

在练习分支中把 `.space 65536` 改为 `.space 32768`，先预测栈符号差值，再构建、查看 nm 并运行 T01。差值应变为 32768；栈顶可能随布局改变。恢复 65536 并重跑。保留测试日志、实际地址和容量，不能只观察 `stack ready` 这句话。

解释题：“为什么清零 BSS 不能覆盖活跃栈？”参考口述：“Rust 已经用栈保存调用状态。清零若覆盖它，会破坏返回地址或局部数据，所以 BSS 边界与启动栈分开。入口先建立栈，之后才进行需要函数调用的初始化。”

若断点不到入口，核对构建产物、固件、loader 地址和 QEMU 调试端口；若静态断言失败，检查数据段和清零边界。本章还没有建立用户栈、异常入口或任务切换。

[下一章：内核输出第一句话](07-console-and-panic.md) · [返回索引](../index.md)
