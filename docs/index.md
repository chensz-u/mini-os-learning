# 中文教程索引

本教程用原教学内核讲解 00—21 章和 L01—L19 实验。[L20](../labs/L20/README.md) 用 ArceOS 版验证断电恢复，[L21](../labs/L21/README.md) 用共享页和阻塞等待完成双向通信，[L22](../labs/L22/README.md) 给父进程的等待加上期限。复现课程请用[教学内核手册](teaching-kernel.md)。要在 ArceOS 上运行同一套用户程序，请看[双内核源码导航](architecture.md)和[迁移入口](../migration/arceos/README.md)。

M1 解释基础和启动，M2 解释用户程序与调度，M3 解释页、进程、文件与用户 shell；v0.4 增加使用与稳健性改进练习。命令在仓库根目录的 Linux/WSL2 终端执行；M3 的 `mini-os>` 才接受用户命令，M1/M2 没有交互 shell。基础章用宿主测试解释 Rust 和纯逻辑。第一次复现读[快速开始](quickstart.md)。

M1 快照为 `v0.1.0`，章节标签 `lesson-00` 至 `lesson-07`；M2 快照为 `v0.2.0`，章节标签 `lesson-08` 至 `lesson-13`；M3 为 `v0.3.0`，章节标签 `lesson-14` 至 `lesson-21`。通过 `git tag --list` 核对存在的标签。每组章节共用该里程碑最终源码，阅读不同机制时从同一快照定位文件。切换前先保存自己的修改；实验用独立 worktree，不覆盖练习。M1/M2 源码在冻结标签中，当前 M3 主干中的 mm/task/syscall 已变化；旧章源码链接需在相应快照中阅读。

```sh
git status --short
git tag --list
git worktree add --detach ../mini-os-M1 v0.1.0
```

| 章节 | 阶段 / 章节标签 | 前置条件 | 运行入口 | 主要观察 |
| --- | --- | --- | --- | --- |
| [00：这台电脑里，谁在执行谁](lessons/00-overview.md) | 0 / `lesson-00` | 一点 CPU、程序概念 | `make run CASE=T01` | 宿主环境、QEMU、固件和内核的两层关系 |
| [01：地址、栈和堆](lessons/01-memory-basics.md) | 0 / `lesson-01` | 00；变量、函数 | `make host-test` | 对象生存期、固定数组与启动栈 |
| [02：刚好够用的 Rust](lessons/02-rust-basics.md) | 0 / `lesson-02` | 01；结构体、数组 | `make host-test` | 借用、`Option`、`Result` 与错误分支 |
| [03：库和能启动的程序](lessons/03-library-and-kernel.md) | 0 / `lesson-03` | 02 | `cargo test -p learning-core` | 纯逻辑库不负责机器入口 |
| [04：可复现的目标环境](lessons/04-environment.md) | 1 / `lesson-04` | 03；能操作 Linux 终端 | `make doctor` | 固定版本、目标架构、固件摘要 |
| [05：源码变成可执行文件](lessons/05-build-and-link.md) | 2 / `lesson-05` | 04 | `make build CASE=T01` | ELF、裸二进制、入口和链接段 |
| [06：CPU 进入第一段 Rust](lessons/06-entry-and-stack.md) | 2 / `lesson-06` | 05；GDB | `make debug CASE=T01` | 设置 `sp`、进入 Rust、清零 BSS |
| [07：内核输出第一句话](lessons/07-console-and-panic.md) | 2 / `lesson-07` | 06 | `make test` | SBI 字符输出、正常结束与 panic |
| [08：让内核运行一个用户程序](lessons/08-user-mode.md) | 3 / `lesson-08` | 05—07；栈 | `make test CASE=T03` | 用户 ELF、sret、U 态与 exit |
| [09：系统调用不是普通函数调用](lessons/09-syscall-abi.md) | 3 / `lesson-09` | 08 | `make test CASE=T04` | 参数寄存器、错误码、区间检查 |
| [10：一个程序出错，后面的程序还要运行](lessons/10-batch-and-fault.md) | 3 / `lesson-10` | 08—09 | `make test CASE=T05` | 固定任务表、用户异常与续行 |
| [11：暂停一段程序，要保存什么](lessons/11-trap-context.md) | 4 / `lesson-11` | 09—10；寄存器 | `make test CASE=T06` | 272 字节上下文与内核栈前提 |
| [12：用户主动让出 CPU](lessons/12-yield-scheduling.md) | 4 / `lesson-12` | 10—11 | `make test CASE=T06` | 协作轮转与顺序断言 |
| [13：任务不配合，时钟仍然切换它](lessons/13-timer-preemption.md) | 4 / `lesson-13` | 11—12 | `make test CASE=T07` | 10 ms 时钟、peer 进展与限时观察 |
| [14：内核怎样分配内存](lessons/14-allocation.md) | 7A / `lesson-14` | 01—03、11—13 | `make test CASE=T08` | 堆与 Frame、受控耗尽、Drop 与重用 |
| [15：程序的地址为什么要翻译](lessons/15-address-translation.md) | 7B / `lesson-15` | 14；位运算 | `make build CASE=T08` | Sv39 索引、ELF 权限、satp 与刷新 |
| [16：不同程序的内存怎样隔开](lessons/16-memory-isolation.md) | 7B / `lesson-16` | 09、14—15 | `make test CASE=T08`、`CASE=T09` | 同 VA 不同值、完整跨页验证与保护 |
| [17：程序怎样变成父子进程](lessons/17-process-lifecycle.md) | 8 / `lesson-17` | 11—16 | `make test CASE=T10`、`CASE=P01` | eager fork、exec、wait、六轮回收与孤儿 |
| [18：磁盘先按块读写](lessons/18-block-device.md) | 9 / `lesson-18` | 14—17；环境 | `make test CASE=T11` | 专用映像、轮询 VirtIO、刷新边界 |
| [19：从数据块到文件名](lessons/19-files-and-descriptors.md) | 9 / `lesson-19` | 09、17—18 | `make test CASE=T11`、`CASE=T12` | inode/fd/offset、模式错误与同映像重启 |
| [20：把已有能力串成命令行](lessons/20-user-shell.md) | 10 / `lesson-20` | 09、17—19 | `make run`、`make test CASE=T12` | 用户 shell、参数、文件 ELF 与错误恢复 |
| [21：复现、调试和完整演示](lessons/21-reproduce-and-debug.md) | 11 / `lesson-21` | 00—20 | `make doctor`、`make host-test`、`make test` | 证据、历史快照、调试与完整复现 |

以上章节最低工具依赖统一为[环境说明](environment.md)中的 M1 组合；第 01 章的 C 例子还使用 `build-essential` 提供的 `cc`。M1 教材按概念拆章，基础与启动源码在同一个里程碑快照中对照阅读，标签不代表八套不同内核。

各章包含动手入口与口述解释。当前 v0.5 对用户 Shell 增加有界匿名管道和文件重定向；复现见 [教学内核的管道演示](teaching-kernel.md#v05-本地管道与重定向)，对象所有权和阻塞设计见[管道与 Shell 设计](design/pipe-and-shell.md)。展示阶段成果使用 [M1 演示](demos/m1-boot.md)、[M2 演示](demos/m2-tasks.md)和 [M3 演示](demos/m3-shell-and-files.md)，机制查[内存](design/memory.md)、[进程](design/processes.md)、[文件](design/files.md)与[syscall 表](design/syscalls.md)，环境问题查[环境说明](environment.md)和[故障排查](troubleshooting.md)。

## 实验路线

实验说明位于当前完整版本，独立 worktree 切到指定基线。L01—L04 的基线不会包含这些新实验文件，所以 README 使用 LAB_DIR 保存原仓库的绝对路径。

| 实验 | 基线 | 类型 / 检查 |
| --- | --- | --- |
| [L01：值与地址](../labs/L01/README.md) | `lesson-07` | 宿主 C 程序；对象值与合法指针 |
| [L02：十进制解析](../labs/L02/README.md) | `lesson-07` | starter / solution；溢出拒绝 |
| [L03：no_std 与 core](../labs/L03/README.md) | `lesson-07` | starter / solution；宿主与裸机目标差异 |
| [L04：启动日志](../labs/L04/README.md) | `lesson-07` | starter / solution；运行位置与恢复 |
| [L05：write 边界](../labs/L05/README.md) | `lesson-13` | 运行与源码观察；参数、返回值、错误分支 |
| [L06：批处理故障](../labs/L06/README.md) | `lesson-13` | 运行与源码观察；非法指令、断点、下一任务 |
| [L07：yield 顺序](../labs/L07/README.md) | `lesson-13` | starter / solution；协作与预期顺序失败 |
| [L08：时钟抢占](../labs/L08/README.md) | `lesson-13` | 运行与源码观察；持续任务与 observed-live |
| [L09：页分配耗尽与回收](../labs/L09/README.md) | `lesson-21` | 受控预算耗尽、地址唯一、释放重用 |
| [L10：相同虚拟地址](../labs/L10/README.md) | `lesson-21` | 运行与源码观察；各自值与根页表 |
| [L11：用户参数跨页](../labs/L11/README.md) | `lesson-21` | 合法跨页成功；起点有效但末页无效拒绝 |
| [L12：父子进程](../labs/L12/README.md) | `lesson-21` | 父子返回值、eager copy、exec 23 |
| [L13：结束进程的回收](../labs/L13/README.md) | `lesson-21` | exit 放页、wait 收结果、六次恢复 |
| [L14：重启读文件](../labs/L14/README.md) | `lesson-21` | 同映像两次启动、内容与摘要 |
| [L15：完整命令路径](../labs/L15/README.md) | `lesson-21` | shell→fork→文件 exec→exit→wait |
| [L16：引号参数](../labs/L16/README.md) | `v0.4.0` | starter / solution；固定缓冲区状态机 |
| [L17：资源用满与重用](../labs/L17/README.md) | `v0.4.0` | starter / solution；进程、fd 和请求限额 |
| [L18：独立实现阻塞 waitpid](../labs/L18/README.md) | 本地 `ba2795a` 固定完整提交 | starter / solution；登记、完成、失败写回保留与 idle 解释 |
| [L19：位图与块归属一致性](../labs/L19/README.md) | `3e77d98` 工具基线及当前实验脚本 | 独立算法、八项验收、三种临时镜像损坏观察 |
| [L20：在日志重放途中再次停机](../labs/L20/README.md) | ArceOS 日志盘与当前实验脚本 | 独立实现恢复计划、逐步中断、对照 7 组 QEMU 证据 |
| [L21：共享内存中的请求与回复](../labs/L21/README.md) | ArceOS 无盘 Shell | 用 Rust 实现阶段发布和等待，验证 32 轮交接并解释最后一次唤醒 |
| [L22：限时等待子进程](../labs/L22/README.md) | ArceOS 进程管理 | 接通时钟中断与等待队列，验证超时、重试和退出状态的归属 |

L09—L15 为有界观察与解释实验，参考答案各在其 solution.md；不会要求读者一次补完整页表或驱动。L16/L17 的 starter/solution 补丁分别练习引号解析和资源限额，详见 [v0.4 使用说明](updates-v04.md)。当前 `make host-test` 运行纯逻辑、文件/更新、运行器、构建产物和 L19、L20 参考解答回归；`make test` 按当前 cases.json 运行 T01—T41 与 P01，共42场景。结果仍须以自己实际输出为准。旧 M2 的物理槽位与区间检查不包含 Sv39 隔离，阅读时不要混用当前源码。
