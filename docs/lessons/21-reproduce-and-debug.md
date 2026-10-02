# 21：复现、调试和完整演示

本章回答：怎样让另一位学生依据仓库复现，而不是只看作者的截图？前置为第 00—20 章；最终基线为 M3 `lesson-21` / `v0.3.0`，旧里程碑使用 M1 `v0.1.0`、M2 `v0.2.0`。这些里程碑各保留自己的源码与脚本，不能用当前 M3 文件代替历史版本。

## 先建立一份不含自己修改的环境

在 Linux/WSL2 中按[环境说明](../environment.md)准备固定 Rust、目标、QEMU 与工具。工作目录为仓库根，检查实际标签后建新 worktree：

```sh
REPO_DIR="$(pwd)"
git status --short
git tag --list
git worktree add --detach ../mini-os-reproduce v0.3.0
cd ../mini-os-reproduce
make doctor
make fmt
make host-test
make docs
make test
cat build/results.json
```

`doctor` 验证工具与固件；fmt 是本项目代码格式；host-test 含核心 42 项、文件层 4 项 Rust 测试与 3 项 runner 回归；docs 检查本地链接和结构；T01—T12 与 P01 才是实际 QEMU 执行。每条返回成功要分别记录，不用“一个 PASS”盖过前面失败。

T02 故意内核 panic，是受控诊断场景；T07 保留 spin 持续运行到三秒观察窗口，由宿主终止并按 observed-live 判定。其他场景要求正常关闭或完成。T11 启动同映像两次，T12 自动输入 shell 工作负载。`build/results.json` 只记录最近一次 test 调用覆盖的项；跑一次单 CASE 后不把它当全套结果。

## 从第一条故障缩小范围

看到不符时保存完整 `tests/logs/Txx.log`，先辨认用户 fault、内核 panic、工具构建错误还是 runner 超时。找第一条相关错误，记录 CASE、当前 commit、工具版本、必需输出缺项和禁止输出。文件问题同时记录映像名，确认没有在两次启动间重建。

可调试固定入口：

```sh
make debug CASE=T08
```

在第二个 Linux 终端、相同 worktree 运行：

```sh
gdb-multiarch build/kernel.elf -ex 'target remote :1234'
```

QEMU 以 `-S -s` 暂停等待，GDB 连接后按需 `break rust_main`、`continue`，也可在 trap_handler 断点观察整数 Context 与 CSR。调试停顿改变宿主时间与输出节奏，所以不要拿断点运行判断 T07 的三秒观察窗。退出用 QEMU `Ctrl+a` 后 `x`，关闭 GDB。

## 演示与解释

按 [M3 演示](../demos/m3-shell-and-files.md)运行隔离、保护、生命周期、持久性和 shell。分别解释五条证据：同 VA 不同值；合法/非法跨页；fork 父子分支和 status=23；同映像重启内容一致；用户 fault 后 shell 继续。最终字样不能替代这些机制相关结果。

源码路线是启动与 trap → task/Memory → syscall → fs → 用户运行库与 shell。设计页说明[内存](../design/memory.md)、[进程](../design/processes.md)、[文件](../design/files.md)与[系统调用](../design/syscalls.md)，来源记录说明复用组件。每条讲述都应指向代码与实际日志，而不是声称全部自研。

## 练习与恢复

完成 [L15](../../labs/L15/README.md)。解释题：T11 的磁盘摘要相等为什么仍不能单独证明文件内容正确？相等只能证明读后映像没变，正确内容还必须由第二次 cat 的字符串断言验证；如果写错了内容，相等摘要也可能成立。

```sh
git diff --exit-code
cd "$REPO_DIR"
git worktree remove ../mini-os-reproduce
```

只有确认练习无需要保存的修改才移除。当前目标是单核教学系统，没有多核、浮点上下文、GUI、网络、完整 POSIX、任意断电恢复或生产环境验证；这些限制与已经通过的有界教学测试同时成立。

讲给老师：“我用固定版本、独立源码快照和专用映像复现，每类检查单独保存结果。日志验证具体数据流与失败分支，旧版本切到原标签学习，这样截图与文字都有可重跑的依据。”

[上一章](20-user-shell.md) · [快速复现](../quickstart.md) · [返回索引](../index.md)
