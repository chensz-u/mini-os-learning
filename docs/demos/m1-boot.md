# M1 启动演示

目标是在五分钟内展示：自己的内核实际执行、启动数据正确、错误路径有诊断。使用 M1 `v0.1.0` 快照或对应 `lesson-07` 标签；标签存在情况由 `git tag --list` 确认。所有命令在仓库根目录的 Linux/WSL2 终端执行。

## 1. 检查准备

```sh
make doctor
make host-test
```

`doctor` 应全项通过，基础库的宿主测试应通过。口述：“编译和测试工具运行在 Linux，接下来 QEMU 模拟 RISC-V 机器，让我们的内核在里面执行。宿主测试只验证纯计算逻辑。”

## 2. 正常启动

```sh
make run CASE=T01
```

固件信息后应看到 `case=T01`、`stack ready`、`static init ok` 和 `RESULT T01 boot-ok`，随后返回 Linux 提示符。口述：“入口汇编先设置栈指针，Rust 入口清零 BSS，并检查零初值与非零初值的静态数据。文字经我们的 console 模块和 SBI 固件输出。”

## 3. 查真实构建产物

```sh
riscv64-linux-gnu-readelf -h build/kernel.elf
riscv64-linux-gnu-nm -n build/kernel.elf
```

定位 ELF 的入口 `0x80200000`、`_start`、`sbss`、`ebss`、`boot_stack_bottom`、`boot_stack_top`。M1 原始布局的启动栈为 `0x80205000..0x80215000`，差值为 65536 字节。口述：“地址来自符号与链接产物。清零区间只覆盖 BSS，活跃栈位于独立段，避免函数执行时把自己的栈清掉。”

## 4. 受控 panic

```sh
make test CASE=T02
make test CASE=T01
```

T02 应报告 `verified`；查看 `tests/logs/T02.log`，应出现 `KERNEL PANIC` 和 `intentional T02`，且没有 `RESULT T01`。随后 T01 仍通过。口述：“T02 在静态检查之后故意触发 panic；panic handler 输出诊断并关机，因此正常完成路径不会继续。这个错误场景也是验收的一部分。”

## 演示结束时说明范围

“M1 已经具备启动、静态初始化检查、输出和受控 panic。接下来要加入用户执行、系统调用和调度，再逐步加入内存、进程和文件。当前没有用户命令行，因此本次演示在关机后结束。”

可保存 `tests/logs/T01.log`、`tests/logs/T02.log` 和 `build/results.json` 作为本机执行记录。截图只辅助展示，具体结果由场景断言、退出状态与构建产物共同确认。
