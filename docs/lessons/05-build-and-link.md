# 05：源码如何变成可执行文件

本章回答：CPU 读不到 Rust 源码，构建后究竟加载什么？先完成第 04 章，用 M1，在仓库根目录的 Linux 终端执行。

## 构建并查看产物

```sh
make build CASE=T01
riscv64-linux-gnu-readelf -h build/kernel.elf
riscv64-linux-gnu-readelf -S build/kernel.elf
riscv64-linux-gnu-readelf -l build/kernel.elf
riscv64-linux-gnu-nm -n build/kernel.elf
```

应产生 `kernel.elf` 和 `kernel.bin`。在 ELF 头记录机器架构和入口 `0x80200000`；在段表定位 `.text`、`.rodata`、`.data`、`.bss`、`.stack`；在符号表找 `_start`、`rust_main` 和栈符号。程序头描述装载段，节表描述链接后的各节，二者不要当成同一个表。

## 从编译到链接

```mermaid
flowchart LR
    accTitle: M1 构建与装载
    accDescr: Rust 与汇编编译后由链接脚本安排地址，生成 ELF，再提取二进制给 QEMU 装载。
    source[Rust 与入口汇编] --> object[目标机器代码]
    object --> link[链接脚本安排地址]
    link --> elf[kernel.elf]
    elf --> objcopy[objcopy]
    objcopy --> binary[kernel.bin]
    binary --> load[QEMU loader 装到 0x80200000]
```

ELF 保存代码、数据、符号和调试信息，GDB 据此解释函数与地址。裸二进制不带 ELF 入口信息，运行脚本显式给出装载地址。本项目两种产物对应同一个内核，分别服务于检查/调试和当前装载方式。

## 链接布局的含义

读[链接脚本](../../os/linker.ld)：`ENTRY(_start)` 指定 ELF 入口；位置计数器从 `0x80200000` 开始；`.text.entry` 放在代码前部；段按 4096 字节对齐。`.data` 保存有初值数据，`.bss` 为运行时清零数据预留空间，`.stack` 为栈预留空间。后两者为 `NOLOAD`，不能只从 `kernel.bin` 文件长度判断运行时占用的内存范围。

接着读 [os/build.rs](../../os/build.rs)，看到链接脚本参数和场景配置；再读 [build.py](../../scripts/build.py)，看到目标编译、ELF 复制和 objcopy，接着核对 [run.py](../../scripts/run.py)的 loader 地址。这条路线把“编译通过”和“加载到正确地址”连起来。[rCore 第一章](https://rcore-os.cn/rCore-Tutorial-Book-v3/chapter1/index.html)提供编译、布局和入口的对照讲解。

## 小实验与答案

保存 nm 输出中栈底、栈顶和 BSS 边界，计算栈容量，随后执行 `make test CASE=T01`。不要改 loader 地址试图碰碰运气。解释题：“ELF 入口正确，是否意味着运行脚本一定装载正确？”参考答案：没有。裸二进制由 loader 按参数装载，必须另外核对地址。

演示时说：“链接脚本决定指令和数据的地址，ELF 让我查入口与符号；QEMU 当前加载提取出的二进制，因此显式装载地址必须与布局一致。”若 ELF 构建成功但 objcopy 缺失，先修工具链，不能拿上一次留下的 bin 当作本次构建成功。

[下一章：CPU 进入第一段 Rust](06-entry-and-stack.md) · [返回索引](../index.md)
