# M2 用户程序与调度演示

目标是用实际 QEMU 输出说明用户执行、错误返回、故障续行、yield 与时钟抢占。使用 `lesson-13` 或 `v0.2.0`；先运行 `git tag --list` 核对标签。命令在仓库根目录的 Linux/WSL2 终端执行，环境与 M1 相同。

## 准备与用户执行

```sh
make doctor
make host-test
make test CASE=T03
cat tests/logs/T03.log
```

观察用户求和 30、任务退出码 7 和完成。口述：“用户 ELF 被装入物理槽位，sret 切到 U 态运行；用户返回值经 exit 系统调用进入内核。QEMU 正常退出由内核在任务结束后调用 SBI 实现。”一次实际记录见 [m2-user.log](m2-user.log)。

## 系统调用拒绝与故障续行

```sh
make test CASE=T04
make test CASE=T05
cat tests/logs/T04.log
cat tests/logs/T05.log
```

T04 应返回 unknown=-38、invalid=-14、overflow=-14，没有 fault。口述：“内核对未知服务返回 ENOSYS，对地址区间越界或溢出返回 EFAULT，拒绝路径不需要真的解引用坏指针。”

T05 应依次出现 A、非法指令 fault、断点 breakpoint、D、complete。口述：“用户异常结束当前任务，调度器跳过 Zombie 继续下一任务。内核本身仍在运行。”原始记录见 [m2-errors.log](m2-errors.log)、[m2-batch.log](m2-batch.log)。

## 主动轮转

```sh
make test CASE=T06
cat tests/logs/T06.log
```

核对 A1、B1、A2、B2、A3、B3 的顺序。口述：“两个任务在同一核上轮流执行。每次 yield 保存全部整数上下文，选择下一 Ready 任务。write 本身不轮转。”真实记录见 [m2-yield.log](m2-yield.log)。

## 不主动 yield 的任务

```sh
make test CASE=T07
cat tests/logs/T07.log
```

核对 spin start、peer complete、tick=1 至 3 与 observed。口述：“spin 没有 yield 也不会退出；SBI 定时事件把它打断，peer 仍获得执行机会。这里三秒后由宿主 runner 停止 QEMU，输出 observed 表示观察目标成立，没有声称所有任务完成。”真实记录见 [m2-preempt.log](m2-preempt.log)。手动运行 T07 时用 `Ctrl+a` 后按 `x` 退出。

## 展示范围与留档

“M2 使用最多 8 项的固定任务表和物理槽位，保存 31 个整数寄存器。系统调用同步完成，所有任务共用内核栈；浮点状态尚未支持。当前还没有 Sv39 内存隔离、fork/exec、文件系统和用户命令行。”

演示收尾运行 `make test`，保存 `tests/logs/` 与 `build/results.json`。本文件附带日志是一次实际执行记录，自己验收时重新生成日志，核对结果规则与退出行为；不要把旧文件的标记当成本机复现证据。
