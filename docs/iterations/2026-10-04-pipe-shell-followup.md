# 2026-10-04：管道与 Shell 缺陷收尾

## 范围与基线

本轮在 `mini-os-v04` 的 `feat/v04` 工作副本内完成，只做本地代码、测试和文档修改。开始时 HEAD 为 `5eccb70fae7d69d6210c44af3b42d2e3f6fddfb7`；已有 41 个工作区路径保持在位，开始差异快照及未跟踪源码快照保存在 `.local-evidence/pipe-shell-followup-2026-10-04/`。本轮没有提交、推送、PR、发布、合并或移动标签。

沿用独立 Cargo target `/root/.cache/minios-pipe-and-shell-2026-10-04-target`、`Ubuntu-C5-20.04`、Rust 1.85.0、QEMU 4.2.1、单构建任务和低优先级运行；完整回归前清除了 `MINI_OS_ROUNDS`、`MINI_OS_FD_ROUNDS`、`MINI_OS_FRAME_LIMIT`、`MINI_OS_FRAME_REPEATS`、`FORK_MODE` 覆盖。所有磁盘场景由测试入口生成独立 `build/test-*.img`。

开始时，主仓库手动镜像 `mini-os-learning/build/fs.img` 的 SHA256 为 `05e3470688980223d43a202ef893a7c06d26005d7b212945b6825c11676d465d`；改进工作区的 `build/fs.img` 不存在。完整测试前已有的 149 个日志/结果文件和 `build/results.json` 已归档到 `.local-evidence/pipe-shell-followup-2026-10-04/pre-full-suite-archive/`，没有拿历史日志代替本轮结果。

## 发现与修改

| 范围 | 修改与证据 |
| --- | --- |
| `wc` 输出错误 | 原 `println_to` 丢弃 `write_all` 错误，导致下游已退出、管道无读端时计数输出失败但 `wc` 仍返回 0。真实 T34 RED 日志 `T34-red/T34-boot1.log` 显示 102400 字节输入后 `wc exit=0`、Shell 中间阶段 `exit=0`，而末阶段命令退出 127。`wc` 现在先把完整摘要格式化到有界缓冲，再用 `write_all` 写 fd 1；格式或写入失败时尽力向 stderr 报错并返回 1，不会因 stderr 再次失败递归输出。 |
| `wc` 目标系统回归 | T34 增加大输入 EPIPE 复现链及同一镜像重启后的文件核验；T35 用协调管道保证消费者先关闭输出读端，再放行 wc 完成输入和输出，覆盖正常输出、关闭 fd 1、方向错误的 fd、EPIPE 和文件追加 ENOSPC。`scripts/pipe_acceptance.py` 校验具体 errno、任务状态和 Shell 阶段退出码。T34 与 T35 本轮 QEMU GREEN 分别见 `.local-evidence/pipe-shell-followup-2026-10-04/T34-green-console.log`、`T35-targeted-console.log`；退出码均为 0。 |
| 正常内存 Shell 入口 | `scripts/test_memory_shell.py` 的固定 22 项数量及旧 `[shell] child exit=0` 断言已过期。脚本现在对照 `NORMAL_FILE_PROGRAMS` 的确切 24 项清单，排除测试程序并关联 cowdemo、heapdemo、vmstat 的应用输出、任务退出和 Shell 阶段退出。验收器负例拒绝漏运行、非零退出、阶段不匹配、测试应用混入、额外管道跟踪。旧入口 RED 见 `memory-shell-red-console.log`，修复后实际运行成功，最终控制台和退出码见 `memory-shell-green-final-console.log` 与 `memory-shell-green-final.exit`。 |
| 关闭端点唤醒 | T32 每轮确认同一 PID 已 Waiting，再关闭最后 writer/reader 或触发持有最后 writer 的子任务真实异常退出；检查对应 PID 恢复并返回 EOF=0 或 EPIPE=-32，且子任务以 -11 退出。无关副本关闭、fork/dup2 保留及 fd/pipe 槽复用也纳入每轮链；dup2 替换用例先确认满管道写者已经 Waiting，再用 fd 3 覆盖 fd 5 上的最后读端，同一写者恢复为 -32 并退出 57。实际日志 `tests/logs/T32.log` 有 100 个连续轮次，验收器逐轮检查顺序和 PID 关联。各轮均为 tasks=1、pipes=0、frames=27、heap=129472，未见资源增长。关闭端点场景通过；本轮没有因此修复内核管道缺陷。 |
| T31 同时竞争 | 新 competition 子场景用共同启动门确认两个写者都已经因满管道 Waiting 后才开始读取。各写者发送 16384 字节可区分序列；验收器核对每个写者的字节次序、总量、校验和与退出状态，不假定跨写者原子性。`tests/logs/T31.log` 记录两个 writer 的并发等待、各自退出 60/61、总流 32768 字节以及 Frames=25、heap=117792 的资源恢复。 |
| 正常构建跟踪 | `os/build.rs` 只在 T31/T32/T33/T35 测试构建启用逐次 pipe park/resume 详细记录。正常 Shell 保留任务结果与错误输出，不打印每个管道等待事件；控制接口仍不进入普通应用清单。 |

T32 的 100 轮是本轮新加的重复证据，不回写旧日志。此前记录曾把“只循环 100 次的 buffered EOF”和多条各执行一次的路径合写为 100 轮；本报告据代码和原始日志更正覆盖含义。此前 T31 的两个写者有串行门控；本轮同时竞争是新增场景。旧记录的勘误附在 `docs/iterations/2026-10-04-pipe-and-shell.md` 末尾。

## 实际验证

完整命令及原始输出保存在证据目录。完整构建任务使用 `CARGO_BUILD_JOBS=1`、上述独立 `CARGO_TARGET_DIR` 和 `nice -n 19 taskset -c 0`。

| 命令 / 场景 | 本轮结果 |
| --- | --- |
| `python3 scripts/test.py T31`、`T32`、`T34`、`T35` | 实际 QEMU 定向场景通过；日志和退出码分别保存在证据目录。 |
| `python3 scripts/test_memory_shell.py` | 实际启动独立测试镜像成功：cowdemo、heapdemo、vmstat 均执行并退出 0；普通程序清单 24 项，测试控制符号缺失。 |
| `make host-test` | 60 个 Rust 测试通过、1 个 ignored；42 个 Python 测试通过。原始输出 `make-host-test-dup2-final.log`，退出码 0。 |
| `make fmt` | 退出码 0；原始输出 `make-fmt-dup2.log`。 |
| `make test` | 36 个唯一场景 T01–T35 与 P01 全部通过，结果在 `build/results.json`，每项链接到本轮日志/运行记录。T14 实际 1000 轮、T18 8 轮；T16/T19 使用 eager，其余使用 COW。T02 预期 panic 合同通过；T07 的 `timed_out=true` 是原 live-observation 合同，其他场景没有用超时当通过。T34 的两次启动及 T11 的双启动均保留分启动元数据。完整日志 `make-test-final.log`，退出码 0；该次运行源码摘要为 `cc259369ea59d3f84eee0175f9e53e7924bf9ce00e2043c2de54bb3a4ec14247`。 |
| `make upgrade-test` | 退出码 0。独立临时镜像验证 v0.3 数据保留、只读启动、更新 24 个应用、旧内核启动新应用及重启后数据未变。原始输出 `make-upgrade-test.log`。 |
| 正常 Shell 构建与入口 | `make build CASE=shell` 退出码 0，以默认 COW 构建；实际 ELF SHA256 为 `e2d7a327565c3f4fa0288997fbd64d2b208f7b3f6dc2d0a98261d4e31ccd6b89`。`scripts/test_memory_shell.py` 的实际三程序 QEMU 结果如上。普通构建清单与 `NORMAL_FILE_PROGRAMS` 的 24 项一致，未发现 `frame_audit`、`test_hooks`、`test_control`、`active_count`、`cancel_test_owner` 符号；核对结果在 `normal-shell-check.txt`。 |
| 文档和差异 | `make docs` 退出码 0：22 lessons、18 labs、99 documents、9 Mermaid blocks；`git diff --check` 最终退出码 0。原始日志和退出码分别为 `make-docs-delivery.log/.exit` 与 `git-diff-check-delivery.log/.exit`。Git 输出的 CRLF 提示不影响 diff whitespace 检查。 |

最终 T32 定向运行的真实顺序记录例：第一轮 PID 5 的 writer 先显示 Waiting，父进程用 dup2 覆盖最后 reader，随后同一 PID 返回 -32、退出 57；PID 8 的 reader 先 Waiting，最后 writer 被关闭，随后同一 PID 返回 0；PID 9 的 writer 先 Waiting，最后 reader 被关闭，随后同一 PID 返回 -32；PID 10 等待时由 PID 11 发生 cause=2 异常并退出 -11，PID 10 随后返回 EOF。该顺序在连续 100 轮的事件链中逐轮核对，不只依赖全局 park/resume 数量。

最终需求复核发现最初新增的 dup2-replacement 仍只证明“替换后直接 EPIPE”。正式负例 `test_t32_rejects_dup2_without_blocked_wakeup` 先得到 RED（验收器没有拒绝无挂起/恢复链的日志），修正测试程序和局部验收后得到 GREEN。真实 `T32-dup2-wakeup-success/T32.log` 有 100 个 dup2 最后读端替换与同 PID 恢复链，资源仍精确恢复；没有据此发现内核缺陷。该次收尾修改只涉及 T32 用户测试和 Python 验收，正常 Shell 行为与升级算法未变。

## 仍有限制

验证仍是 QEMU 单核和 MiniOS 当前的阻塞/退出 ABI，不证明真实硬件时序、多核竞争、POSIX `PIPE_BUF` 原子性、SIGPIPE、文件系统断电恢复或任意全局分配器失败。新场景通过说明本轮有了目标系统覆盖，不代表管道功能已达到完整 POSIX 行为。

第一次完整通过的结果在 `full-default-before-dup2/` 保留；补齐 dup2 已阻塞写者链后，最后一次完整运行重新得到 36 个通过项。普通 Shell 的实际三程序 QEMU 发生在这项 T32 专用测试修改之前，交付校验会逐个比对最终普通内核和全部普通应用与该次实际运行的 ELF 摘要，保证普通运行证据仍对应交付产物。升级逻辑和普通程序在最后这项测试修改中没有改变，未无理由重复升级实验。

证据目录 `.local-evidence/pipe-shell-followup-2026-10-04/` 保存开始状态、未跟踪源码快照、历史日志归档、RED/GREEN 日志、各命令退出码、完整结果与原始 QEMU 日志。交付原始日志、分启动 JSON、实际 ELF、四张关键测试镜像及关联摘要归档到 `final-default-suite/`；最终校验结果为 `final-integrity.json`，完整源码清单为 `source-delivery-manifest.json`，实际命令索引为 `commands-delivery.json`。