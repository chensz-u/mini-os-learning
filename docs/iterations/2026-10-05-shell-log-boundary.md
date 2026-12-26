# 正常 Shell 定时器诊断边界修复（2026-10-05）

本轮修复正常 Shell 命令回显被异步诊断打断导致的验收假失败，只修改日志条件与验收合同，没有改变定时器、trap、调度、等待或内存算法。所有工作本地完成，未提交、推送、发布、合并或移动标签。证据目录为 `.local-evidence/shell-log-boundary-2026-10-05/`。

## 基线与 RED

开始分支为 `feat/v04`，HEAD 为 `5eccb70fae7d69d6210c44af3b42d2e3f6fddfb7`。已有未提交源码和未跟踪文件全部保留；`status-start.txt`、`start.diff`、`source-start.json`、`untracked-start/` 保存基线，`prior-logs/` 归档会被覆盖的历史结果。项目没有额外的本地 AGENTS.md，遵循本轮用户提供的规则。

四份外部复核日志只复制到 `external-red/`，原文件不修改。旧验收器对其中三份报 `vmstat: expected one command prompt`，一份接受。四份均有 cowdemo、heapdemo、vmstat 的任务退出 0、三个不同子任务的 Shell 阶段退出 0 和 session-complete；因此不能将拒绝解释成程序或内核失败。原始交错包括 `mini-os> vmsta[timer] tick=2` 后接 `t`，以及提示符与命令之间插入 timer 行。旧规则与具体应用证据见 `external-red-verification.log`。

正式回归位于 `scripts/test_harness.py`。它要求正常日志中的独立 timer 行、提示符内插入和命令字符内插入均明确拒绝。修改前三个子例失败：独立行被接受，另外两个因缺少完整命令提示行拒绝，而没有明确诊断合同。RED 命令退出 1，保存在 `formal-red.log/.exit`；修改后三个子例及原有正常 Shell 正反例均通过，见 `formal-green.log/.exit`。

## 最小修改

`os/build.rs` 声明 `timer_probe`，除 `CASE=shell` 外保持启用；`os/src/task.rs` 仅在前三次 tick 的打印块前增加该编译条件。`TICKS += 1`、`arm_timer()`、T07 观测条件和 `task::next(true)` 均未修改。所有非 shell 课程及测试继续保留原前三次 timer 证据；检索当前 cases.json，只有 T07 明确要求 `[timer] tick=3`，T17 要求 idle timer 唤醒，T29 要求 timer 整数现场。

`scripts/memory_shell_acceptance.py` 明确拒绝任何位置的 `[timer] tick=`，不清洗或修复日志。原来的命令完整行、分程序输出、任务退出、Shell 阶段退出、不同子 PID、COW 指标、准确普通应用清单、panic/fault 和 pipe 跟踪检查保持。`scripts/test_harness.py` 添加上述窄回归；`scripts/test_memory_shell.py` 和共享启动器本轮未修改。

## 本轮实际验证

复用 Ubuntu-C5-20.04，Rust 1.85.0、QEMU 4.2.1；未升级工具或重启 WSL。构建和运行统一使用：

```sh
env PATH=/root/.cargo/bin:/usr/bin:/bin CARGO_BUILD_JOBS=1 \
  CARGO_TARGET_DIR=/root/.cache/minios-shell-log-boundary-2026-10-05-target \
  nice -n 19 taskset -c 0 <命令>
```

继承环境的 FORK_MODE 和轮次/失败矩阵覆盖均未设置，记录在 `environment.log`。本轮正常 Shell、T07、T17、T29 实际使用默认 COW，运行记录保存具体配置。

| 命令 | 结果与入口 |
| --- | --- |
| `python3 scripts/test_memory_shell.py` | 退出 0；原入口实际 GREEN，24 项精确普通应用、控制符号缺失、三个命令及关联退出均通过。`original-entry.log` 与 `original-entry/` 保存日志、ELF 和运行 JSON。 |
| `python3 .local-evidence/shell-log-boundary-2026-10-05/repeat_shell.py` | 固定执行 10 次，不重建、不按结果补跑；全部退出 0 并通过同一严格验收器。每次独立镜像、日志、输入记录和运行 JSON。 |
| `python3 scripts/test.py T07` | 退出 0，前三次 tick、抢占与持续运行观测通过；QEMU 被超时终止是该场景原有 observed-live 合同，不是正常退出。 |
| `python3 scripts/test.py T17` | 退出 0，阻塞等待、异常子进程链、全部 Waiting 后 idle timer 唤醒及资源断言通过。 |
| `python3 scripts/test.py T29` | 退出 0，timer 边界 31 个整数现场及既有等待/缺页/fork/exec 检查通过。 |
| `make host-test`、`make fmt`、`make docs` | 均退出 0；宿主正反例、格式和文档检查通过。具体测试计数与输出见对应 `make-*.log`。 |
| `make build CASE=shell` | 退出 0；最后保留普通默认 COW 内核与普通应用，哈希与重复运行构建逐项相同。 |
| `git diff --check` | 退出 0；原始输出和退出码保存。 |

逐次结果如下，不能将它解释为所有输入时序下的数学保证。前三次 tick 不再输出到正常控制台，解决根因不依赖发送节奏。

| 次数 | ready 后输入 | QEMU / 验收 |
| --- | --- | --- |
| 01 | 立即整批 | 0 / PASS |
| 02 | 立即整批 | 0 / PASS |
| 03 | 立即整批 | 0 / PASS |
| 04 | 立即整批 | 0 / PASS |
| 05 | 立即整批 | 0 / PASS |
| 06 | 逐字符，间隔 3 ms | 0 / PASS |
| 07 | 逐字符，间隔 3 ms | 0 / PASS |
| 08 | 逐字符，间隔 3 ms | 0 / PASS |
| 09 | 逐字符，间隔 3 ms | 0 / PASS |
| 10 | 逐字符，间隔 3 ms | 0 / PASS |

间隔仅增加异步交错机会，没有等待前三次 tick，也没有等待程序成功后才发下一命令。`repeat-results.json` 保留全部十次结果；`repeat-build.json` 保存同一 ELF/bin/24 应用与源码摘要。正常 ELF SHA256 为 `d0f23d23b9db0874d083d26f8ed1ce8d45744a75551709630c5f4b3e81d596cc`。

额外一次有界调试观测使用相同冻结正常构建和独立镜像，GDB 实际命中 `trap.rs` 的 supervisor timer 分支、`task::next(true)` 调用位置（解析到 line 81、PC 0x80209f9a）。随后 detach，三个内存命令正常完成并通过验收；GDB 和 QEMU 均退出 0。证据为 `normal-timer-gdb.log`、`normal-timer-probe.log/.json`。第十次启动的 QEMU `-d int` 辅助 trace 没有提供异步 timer 明细，不把它单独当作 timer 运行证明。

## 交付与限制

`final-integrity.json`、`source-final.json` 和 `final.diff` 关联当前源码、差异、正常 ELF、应用、各轮日志和命令；同时逐项检查继承文件仅有本轮四个源码路径发生变化。新增本报告并追加 session_summary，保留历史。外部日志哈希复核不变。

改进工作区 `build/fs.img` 开始和结束均不存在；主仓库手动镜像开始和结束 SHA256 均为 `05e3470688980223d43a202ef893a7c06d26005d7b212945b6825c11676d465d`。所有实际运行使用测试入口或证据目录中的独立镜像。

本轮只改变诊断打印条件，因此执行相关定向回归，没有重新执行全部 36 场景、升级测试或性能矩阵。普通清单、磁盘升级和内存算法均未改动，不以历史通过冒充本轮验证。真实硬件、所有异步输入时序和其他未修改诊断的交错未验证；没有扩大为日志框架或新功能。

## 后续 GitHub 集成补充（同日）

用户随后授权上传合并。PR #2 的完整 CI 在 T34 实际复现同类假失败：quoted argv 结果正确、argvcheck exit=0，但 tick=3 插入 task exit 与 Shell stage exit 之间。原始失败保存在 `.local-evidence/github-pipe-shell-integration-2026-10-05/ci-second-artifacts/tests/logs/T34-boot1.log`；不能据此认定 argv、内存或管道故障。

集成时将 `timer_probe` 的静默范围最小扩为 `shell` 和 `T34`。T34 不要求 timer 标记，保留全部原有精确结果和退出链断言，并新增明确拒绝 timer 跟踪的合同；其写入与重启两个阶段的正式负例先 RED 两项失败，再 GREEN。其他课程/测试（包括 T07/T17/T29）仍保持原诊断。这是前述本地完成之后的有证据补充，不把第一次局部验收改写成当时已经覆盖 T34。集成定向运行、最终完整 CI 与合并状态以 PR #2、CI 和本地集成证据为准。
