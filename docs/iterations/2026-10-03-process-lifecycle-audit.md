# 进程生命周期定向审查与证据补齐记录

本轮仅本地审查和补测。没有发现可复现、需要改动内核逻辑的缺陷；实际解决的是“阻塞父进程等待异常退出子进程”未有组合验收的证据缺口。没有将通过的新测试描述成内核 bug 的修复。

## 源码基线与历史证据

开始时主仓库 `main` 为 `883c720cb22213ab9ecb4132cc6254671129a4b9`，改进工作区 `feat/v04` 为 `dcaa45bae62611e40967f2fd9b78bd622b2ab71d`，两者 tracked Git 状态均干净。复用改进工作区，不合并、不创建提交、不推送、不移动标签。此前私有上传属于历史动作，本轮授权重新限定为本地。

已阅读两个 README、session_summary、前轮[改进记录](2026-10-03-blocking-wait.md)，定位 task、trap/Rust/汇编、mm、syscall、fs、用户 waitpid 和运行器。相关目录及祖先位置未发现额外 AGENTS.md，遵守用户提供的全局工作规则。

此前 T17 和上传前日志修改时间为本地 2026-10-03 20:08 左右。session_summary 将其关联到 dcaa45b；原始目标日志没有逐次记录 Git SHA，因此旧完整18场景和升级记录作为历史执行证据，不冒充本轮验证。`build/results.json` 保留原18场景集合，本轮直接调用同一运行器的 `test.run`，不覆盖该历史集合。

本轮先在修改前重跑原 T17，保存日志，再在独立 target 构建新增测试。前轮记录及手动镜像未修改。

## 三个候选与选择

| 候选 | 触发条件与影响 | 已有证据及缺口 | 成本与选择 |
| --- | --- | --- | --- |
| 阻塞等待期间子进程发生用户异常 | 子触发非法指令，父已 Waiting；若异常退出、唤醒或 reap 出错，父可能挂起、丢状态或泄漏槽/页 | trap 调用 exit_current(-11)，与显式 exit 共用清理；原 T17 仅普通退出，原异常场景未组合阻塞等待 | 低；本轮选择补测，不预判存在 bug |
| 继承 fd 的跨进程生命周期 | fork 共享 OpenFile，父/子 close、exec、exit；错误释放会破坏另一方 fd 或泄漏最后引用 | 源码 Arc clone、exit files.fill(None)、exec保留files；T15是文件模型，T16检查失败后fd，未有完整跨进程成功路径 | 中；留待下一轮共享偏移、各方关闭与最后引用实测 |
| 分配失败覆盖范围 | fork/exec 中间任意分配失败；清理不完整会持续耗页/堆 | RAII拥有Frame/Vec，现有T16只注入Frame位置0/4/8和缓冲区失败 | 中；未遍历所有点、Vec/Arc全局OOM或碎片化，不声称全部覆盖 |

源码确认：fork只在复制成功后写任务槽、增加PID并继承fd；exec只在新地址空间装载成功后替换旧memory/context，fd保持；exit释放地址空间和fd，保留可收取的Zombie，孤儿自动回收；Waiting父计入存活父；wait写回成功后才清Zombie，写回失败保留；无Ready但有Waiting进入idle。单核trap期间关闭SIE，使检查到登记之间没有另一任务退出的交错。上述是当前架构下的审查结论，不是多核证明。

## 集中改动

`user/src/bin/waitcheck.rs` 在已有idle验证后增加16轮：fork子先yield，让父调用1004并阻塞；子执行RISC-V `unimp`（非法指令cause=2）；父检查返回PID和状态-11、再次wait返回ECHILD、逐轮Frame与实际heap恢复初始基线、TASKINFO仅剩一个任务。16轮超过8槽容量，结合任务数量断言验证故障子任务槽可重复使用。最终内核关机前仍要求全部Frame回收。

`tests/cases.json` 的T17要求新增完成标记，并精确计数16条`[fault]`及16条`[fault] waitcheck cause=2`，继续禁止KERNEL PANIC，运行器仍全局禁止USER PANIC。其余场景的fault规则未放宽。并非简单删除fault禁令来掩盖失败。

没有修改os/、ABI、调度器、文件系统、用户库、依赖或历史实验基线。新测试成功，因此无根因修复或内核RED/GREEN可报告。旧日志被新规则拒绝，证明的是缺少新增覆盖，不是原内核运行失败。

## 本轮命令与原始证据

WSL Ubuntu-C5-20.04/root；所有工作经 `nice -n 19 taskset -c 0`，CARGO_BUILD_JOBS=1。原基线使用 `/root/.cache/minios-v05-local-target`；新增测试使用独立 `/root/.cache/minios-lifecycle-audit-20261003-target`，均未改共享工具。调用形式为 `wsl -d Ubuntu-C5-20.04 -u root -- bash <worktree>/.local-evidence/lifecycle-run.sh <log-name> <command>`；基线用原v05-run.sh。辅助脚本仅在忽略目录内，未加入源码。

| 实际命令 | 结果 | 日志入口（相对工作区） |
| --- | --- | --- |
| `python3 .local-evidence/lifecycle-check.py T17`（修改前） | 通过 | `.local-evidence/v05-logs/lifecycle-baseline.log`、`.local-evidence/lifecycle-audit-logs/T17-baseline.log` |
| `python3 .local-evidence/lifecycle-check.py T17`（新增组合测试） | 通过；16次cause2、父park/resume；逐轮页/堆恢复 | `.local-evidence/lifecycle-audit-logs/fault-wait.log`、`tests/logs/T17.log` |
| `python3 .local-evidence/lifecycle-rules-check.py` | 真实日志通过；旧日志、缺一次fault、额外fault、USER PANIC四种证据被预期拒绝 | `.local-evidence/lifecycle-audit-logs/rules-check.log` |
| `python3 .local-evidence/lifecycle-check.py T16` | 通过；fork/exec/缓冲区ENOMEM、页/堆回收与fd偏移保留 | `.local-evidence/lifecycle-audit-logs/allocation-regression.log`、`tests/logs/T16.log` |
| `make host-test`、`make fmt`、`make docs`（由lifecycle-gates.py顺序调用） | 全部通过；54 Rust、12 Python，22章/18实验/85文档/7 Mermaid | `.local-evidence/lifecycle-audit-logs/gates.log` |

表内各命令对应`.exit`文件均为0。结束时工作区仅新增本文、修改waitcheck.rs和cases.json，未提交；`git diff --check`通过。当前忽略的build/kernel.elf最后由T16生成，属于测试构建，不是新发布产物。

新增目标日志实际输出 `USER wait fault-exit rounds=16 status=-11 slots=reused resources=restored`，末尾Frame=14、实际heap=57920，随后`[resource] all frames reclaimed`。数字只适用于此次测试ELF，不是全系统无泄漏、性能提升或任意故障恢复的证明。每条fault附近都有父登记、子exit=-11和父恢复；非法指令是预期输入，不是KERNEL PANIC。

## 边界与尚未执行

T17无磁盘；T16仅用运行器生成的 `build/test-T16.img`。主仓库手动 `build/fs.img` SHA256保持 `05E3470688980223D43A202EF893A7C06D26005D7B212945B6825C11676D465D`。新旧源码target分开，日志保留，不重启WSL、不影响其它项目。

没有新增内核行为或更新磁盘用户应用，故未重复完整18场景、千轮压力、upgrade-test、L18或远程CI；历史通过不等于新增测试版本已重跑全部集合。未测试子page fault/非法内存访问组合、跨进程fd完整成功生命周期、任意OOM、所有注入位置、长时压力、PID溢出、多核/取消/超时、损坏盘恢复。串口轮询、Bare内核保护和外部I/O可能panic等既有限制保留。

后续优先补跨进程fd共享偏移和最后引用回收，再确定分配点边界扩大故障矩阵；发现真正可复现失败后才修改内核。
