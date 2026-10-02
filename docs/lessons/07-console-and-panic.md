# 07：内核输出第一句话

本章回答：没有宿主标准库的 `println!`，文字怎样出现在终端？先完成第 06 章，使用 M1，在仓库根目录的 Linux 终端执行。完成本章后进行[M1 演示](../demos/m1-boot.md)。

## 正常和错误两条路径

```sh
make run CASE=T01
make test CASE=T01
make test CASE=T02
```

T01 应输出自己的启动日志、静态检查和 `RESULT T01 boot-ok`，QEMU 正常退出。T02 在静态检查之后触发 `panic!("intentional T02")`，应出现 `KERNEL PANIC` 与消息，正常完成标记不能出现。测试输出 `verified` 表示当前场景的退出状态、必要与禁止的输出条件满足，不是看到任意 PASS 字符串就成功。

## 输出调用链

按 [main.rs](../../os/src/main.rs)的 `println!` → [console.rs](../../os/src/console.rs)的宏与 `print` → `Console::write_str` → [sbi.rs](../../os/src/sbi.rs)的 `putchar` → `call` 阅读。

项目自己定义 `println!` 宏，使用 `core::fmt` 格式化参数。实现 `fmt::Write` 的 `Console` 把字符串转为字节，逐个交给 SBI console putchar。`sbi::call` 把参数放入指定寄存器，再执行 `ecall` 进入固件服务；当前使用 legacy ID 1 输出字符，ID 8 关机。其含义由本版本固件的接口决定，不能套用另一版本的编号。[OpenSBI 官方仓库](https://github.com/riscv-software-src/opensbi)

SBI 位于内核与固件之间。后续用户系统调用位于用户程序与内核之间，尽管都涉及 `ecall`，服务提供者、特权状态和编号约定不同。

## panic 为什么也有输出

`#[panic_handler]` 接收 `PanicInfo`，打印诊断后调用 `shutdown`；返回类型 `!` 表示这个函数不会返回到正常流程。M1 不进行栈展开或尝试继续运行。T02 是专门选择的受控错误路径，T01 若出现 panic 仍视为失败。

读 [tests/cases.json](../../tests/cases.json)的两组条件，再读 [test.py](../../scripts/test.py)的 `verify` 和 `run`，核对超时、退出状态、必要输出和禁止输出。正常日志见 [m1-boot.log](../demos/m1-boot.log)，受控错误日志见 [m1-panic.log](../demos/m1-panic.log)。它们是一次实际运行记录，自己复现时以新日志为准。

## 最小修改实验与参考解释

在练习分支中，在 `static init ok` 之后新增 `println!("[lab] value={}", 42);`。构建运行 T01，预期在结果标记前看到 `[lab] value=42`。再运行 T02，预期同一行出现在 panic 前。保持原验收标记不变，实验结束后移除新增行并检查两个场景。

解释题：“为什么内核自己写的 `println!` 不依赖 Linux 文件输出？”参考口述：“格式化由 `core` 完成，实际字节由自己的 Console 交给 SBI，固件接到模拟设备。宏名字一样，输出路径由实现决定。panic 也走这条路径，但输出之后关机，不继续正常执行。”

只有固件输出时沿启动链排查；有自己的部分日志时看停在哪一步。M1 至此具备可检查的启动与诊断，后续要让内核运行受限用户程序，再处理它请求的服务。

[返回索引](../index.md) · [M1 演示](../demos/m1-boot.md)
