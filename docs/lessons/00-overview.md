# 00：这台电脑里，谁在执行谁

本章回答一个问题：在 Windows 上启动 QEMU，究竟是哪个系统在运行我们的代码？使用 M1 快照，读完[环境说明](../environment.md)后，在仓库根目录的 Linux 终端操作。读者只需知道 CPU 按指令执行程序。

## 先观察

```sh
make run CASE=T01
```

启动输出通常先出现 OpenSBI 信息，随后出现 `[boot] mini-os-learning case=T01`，最终出现 `RESULT T01 boot-ok`，返回 Linux 提示符。记录固件信息和第一行自己的内核日志，分清它们来自不同程序。若只出现 OpenSBI，请查[故障排查](../troubleshooting.md)。

## 两层执行环境

普通 C 程序向已有操作系统请求输出、内存和文件。这里先由 Linux 运行 QEMU，QEMU 再模拟 CPU、内存与设备，加载固件和我们自己的内核。WSL2 是 Linux 开发环境，QEMU 是其中的宿主程序。

```mermaid
flowchart TB
    accTitle: 宿主和目标机器
    accDescr: Windows 上的 WSL2 Linux 运行编译工具与 QEMU，QEMU 模拟的机器运行 OpenSBI 和教学内核。
    windows[Windows 与 VS Code] --> linux[WSL2 Linux]
    linux --> tools[Rust / Make / Python]
    linux --> qemu[QEMU 宿主程序]
    tools --> image[内核二进制]
    image --> qemu
    qemu --> target[RISC-V virt 模拟机器]
    target --> firmware[OpenSBI 固件]
    firmware --> kernel[自己的内核]
```

QEMU 的 `virt` 平台为虚拟机器提供 CPU 和设备模型，并不对应某一块真实开发板。[QEMU 官方说明](https://www.qemu.org/docs/master/system/riscv/virt.html)

“谁在执行谁”指执行环境与加载关系，不表示内核把 Rust 源码逐行解释。Rust 已在宿主环境编译为 RISC-V 指令；模拟 CPU 按这些指令运行。当前内核输出和关机使用 SBI 固件服务，后续用户程序请求内核则是另一层系统调用。

## 源码阅读路线

从[Makefile](../../Makefile)的 `run` 找到 [build.py](../../scripts/build.py)，确认先生成二进制；再读 [run.py](../../scripts/run.py)的 `command`，找到机器类型、固件和装载地址；随后在 [main.rs](../../os/src/main.rs)找到第一条 `[boot]` 输出。

## 小实验与解释

重新运行 T01，用纸画出 Windows、WSL2、QEMU、固件和内核，并把 `make` 写在正确位置。再运行 `make host-test`，回答测试中的 CPU 与 QEMU 中的 CPU 是否相同。

参考解释：宿主测试程序使用 Linux 宿主的目标架构，调用基础库；QEMU 中的内核使用 RISC-V 裸机目标。二者验证的范围不同。演示时说：“我在 Linux 终端运行构建工具，QEMU 模拟另一台机器。固件完成早期准备后，自己的 RISC-V 内核开始执行并输出日志。”

本章只建立执行关系。下一章解释内核进入函数前为什么必须有栈。

[下一章：地址、栈和堆](01-memory-basics.md) · [返回索引](../index.md)
