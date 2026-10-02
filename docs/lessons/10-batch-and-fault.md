# 10：一个程序出错，后面的程序还要运行

本章回答：任务结束或执行非法指令后，内核怎样继续运行下一项？前置为第 08—09 章，使用 M2 `lesson-13` / `v0.2.0`，在仓库根目录的 Linux 终端运行。

## 观察批处理

```sh
make test CASE=T05
cat tests/logs/T05.log
```

预期依次观察 `USER batch A`、`[fault] fault cause=2`、`[fault] breakpoint cause=3`、`USER batch D` 与 `RESULT T05 complete`。A 正常返回，接下来两项分别执行 `unimp` 与 `ebreak`，触发非法指令和断点异常；D 仍打印并退出。不能把有 fault 日志误判为整个内核崩溃。真实记录见 [m2-batch.log](../demos/m2-batch.log)。PC 地址随构建变化，应从自己的日志抄录。

## 固定表与状态变化

[build.py](../../scripts/build.py) 为 T05 按 `batch_a`、`fault`、`breakpoint`、`batch_d` 顺序生成应用表。[task.rs](../../os/src/task.rs) 的 `TASKS` 最多容纳 8 项，槽位从 `0x81000000` 起，每项相隔 `0x40000`。M2 已知且由仓库构建的 ELF 被内核预先嵌入，不存在文件加载或动态创建任务。

`Free` 表示没有应用，加载后为 `Ready`，选中为 `Running`。正常 exit 把当前项变为 `Zombie`；受处理的用户异常也把它变为 `Zombie` 并记录 -11。`next(true)` 从下一项开始环形扫描，跳过不可运行项。扫描一圈没有 Ready 任务时才关机。M2 的 Zombie 只保留状态与结果，不具备父进程等待或资源回收接口。

沿 [fault.rs](../../user/src/bin/fault.rs) → [trap.S](../../os/src/trap.S) → [trap.rs](../../os/src/trap.rs) 阅读。用户 fault 被限制为结束当前任务；内核自身 trap 则走 `kernel_fault` 并 panic。两类诊断不能混用。这里展示的是受控错误后的调度续行，Sv39 页表与用户/内核内存隔离要到 M3 才加入。

## 动手与口述

完成 [L06](../../labs/L06/README.md)，画出四个任务各自的 `Ready → Running → Zombie` 顺序。读取 fault 源码末尾 `exit(99)`，判断它是否有机会执行：发生异常后内核终止该任务，不再回到下一条用户指令。

解释题：“为什么非法指令没有让 D 消失？”参考口述：“trap handler 识别到用户非法指令，把出错项标为 Zombie，调度器选下一个 Ready 项。内核仍在执行，因此 D 继续运行。这个实验不证明任意错误都能恢复，未列入处理分支的 trap 仍会触发诊断 panic。”

[上一章](09-syscall-abi.md) · [下一章](11-trap-context.md) · [返回索引](../index.md)
