# T18 轮次与阶段关联验收修复

本轮修复Python验收器对日志的误接受，不是fd或内核故障修复。未修改用户程序、内核、CASE注册、输出格式或前轮文件，未启动QEMU。

## 基线

开始时feat/v04的HEAD仍为`dcaa45bae62611e40967f2fd9b78bd622b2ab71d`，已有多项未提交修改及三个报告、两个fd程序未跟踪。全部保留。读取session_summary与[fd记录](2026-10-03-fd-lifecycle.md)，仓库未发现额外AGENTS.md。开始差异保存为`.local-evidence/t18-stage-logs/baseline.patch`，SHA256 `f7c76773090b08ade05e068630060c2a1670cb0ad84607aa9531bbf8e522b000`。收尾差异及未跟踪文件另存哈希；原始目标日志沿用前轮存档。

## 根因、RED与改动

原verify分别检查结果全局数量、phase顺序及资源数值，未限制结果属于哪个阶段。此前合成正例也将结果集中在基线前，掩盖这一缺口。新正式T18StageTests使用按用户程序顺序手写的短合成日志，包含预热exec、基线、单轮/两轮的六阶段和结果、资源恢复及完成；不调用生产校验器生成答案。

修复前执行三项测试方法，出现6个失败（应抛AssertionError却未抛），覆盖集中提前、错阶段、跨轮搬移、缺失后另一轮补齐、退出顺序、预热替代正式事件；重复事件已被旧全局计数拒绝。保存RED输出，不将其描述成目标内核失败。

本轮仅改`scripts/test.py`与`scripts/test_harness.py`。T18局部增加：基线前只允许一组exec结果→exit24作为预热；每阶段从完整phase行至下个phase行划定范围（orphan至该轮资源行），提取现有counts键对应的完整结果/退出行，逐项比较该阶段预期序列。具体顺序来自实际用户程序：

| 阶段 | 阶段内相关事件顺序 |
| --- | --- |
| shared | 子exit21 → 父报告abc |
| independent | 报告ab/ab，无子退出 |
| parent-close | 子exit22 → 父报告旧b、新ab、EBADF |
| child-close | 子exit23 → 父报告c、重开a、EBADF |
| exec | exec程序报告fd3/b/EBADF → exit24 → 父报告c → 失败exec子exit25 → 父报告ENOENT/b/c/EBADF |
| orphan | 中间父exit31 → 后代报告parent0/b/EBADF/exit32 → 后代实际exit32 |

所有正式轮次逐阶段验证，不以预热或另一轮结果补缺。原全局计数、完整行匹配、基线/资源严格相等、阶段/完成顺序、fault和panic检查保留。timer、固件和其它无关输出可插入，不固定PID、PC、Frame或堆数值。校验只针对现有T18，没有引入通用日志框架或要求内核增加PID日志。

## 实际检查与原始证据

经`.local-evidence/t18-stage-run.sh`执行，WSL Ubuntu-C5-20.04/root、nice19/CPU0/jobs1；未构建内核或用户程序。命令输出及对应.exit在`.local-evidence/t18-stage-logs/`，主机测试代码正式保存在仓库，完整真实/变造日志保持忽略状态。

| 命令 | 实际结果 | 日志 |
| --- | --- | --- |
| `python3 scripts/test_harness.py T18StageTests`（修复前） | 退出1，3方法中6个失败，证明误接受 | red.log |
| `python3 scripts/test_harness.py`（初始修复后） | 退出0，13方法通过 | green.log |
| `python3 .local-evidence/t18-stage-check.py` | 退出0，T18-smoke/full/final存档通过，集中搬移122行被预期拒绝；T17存档通过 | archived-evidence.log、moved-122.log |
| `python3 scripts/test_harness.py T18StageTests T17EvidenceTests HarnessTests.test_file_probes_reject_manual_run_before_launch HarnessTests.test_fd_probe_rejects_debug_before_launch` | 退出0，9项定向方法通过，含新完整行边界负例 | targeted.log |
| `python3 scripts/test_harness.py`、`make fmt`、`make docs`（t18-stage-gates.py顺序调用） | 退出0，最终13方法通过；22章/18实验/88文档/7 Mermaid检查通过 | gates.log |

两轮负例防止只检查一轮；补测缺阶段、资源漂移、错字节/状态、字段后缀、重复、提前完成和伪装phase前缀。负例保持全局数量的搬移不会仅因计数错误被拒绝，而由预热或阶段关联检查拒绝。真实日志记录的目标运行属于前轮；本轮实际执行的是新验收器和宿主回归，不声称新的QEMU运行结果。

最终manifest保存HEAD、累计差异与源码、未跟踪报告、存档及变造证据、命令输出/退出码的SHA256和时间；先前源文件哈希与前轮manifest比对，确保仅Python验收器/测试和新文档改变。

## 限制与边界

没有新增内核PID日志，阶段关联依赖现有监督程序的串行阶段、子退出值和结果格式，不能据此独立证明每条退出消息来自某个特定PID。相同内容事件在不同轮之间互换且仍各留完整链，在当前日志格式中无法区分；缺一轮、在另一轮补两份会被拒绝。日志校验不是防止恶意伪造证据的认证机制。

不提交、不推送、不建PR、不发布、不合并main、不移动标签；不改原build/fs.img、其它项目、共享工具、WSL状态。未重跑QEMU集合、upgrade、OOM、fd功能扩展；不新增dup/pipe/unlink。用户程序和目标产物沿用前轮，历史记录保持原样。
