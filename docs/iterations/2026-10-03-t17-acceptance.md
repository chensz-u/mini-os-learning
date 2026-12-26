# T17 异常子进程验收可靠性改进

本轮仅修复验收器误接受日志的问题、加强用户测试的顺序保证，没有发现或修复内核故障，没有扩展内核功能。

## 基线与保留范围

开始时工作区为feat/v04，HEAD `dcaa45bae62611e40967f2fd9b78bd622b2ab71d`。已有waitcheck.rs、cases.json未提交修改，以及未跟踪的[前轮审查记录](2026-10-03-process-lifecycle-audit.md)，均予以保留。未提交差异已保存为`.local-evidence/t17-acceptance-logs/baseline.patch`，SHA256 `94f6fb25e44209bedf91275ae097508278d1e79cf07350c51e665d7eb12515a9`；旧真实目标日志保存为同目录`T17-before.log`。此前记录中的组合场景实际运行通过，不代表旧验收器能够拒绝所有篡改日志，本轮明确补齐这一限制。

## 漏洞与最小修复

旧verify使用`text.count("[fault] waitcheck cause=2")`，因此cause=20也计入。全局fault数量及完成标记也无法证明父先等待、子异常退出、父恢复：删掉异常阶段park/resume仍能通过。

在正式维护的`scripts/test_harness.py`增加T17EvidenceTests，用小型合成日志调用真实verify和当前T17规则。修复前运行四个测试方法，得到11个失败（AssertionError未抛出），包括用户给出的两个复现。这是验收器的RED，不是目标内核失败。其余真实日志不加入Git。

`scripts/test.py`仅为T17增加局部解析。以已有idle恢复标记和16轮完成标记划定阶段，要求边界唯一且顺序正确；抽取wait/fault/task事件，要求16组完整的park → fault → exit → resume。每组整行匹配cause=2、pc和address字段及exit=-11；park和resume必须同父、同子，父子不同、各轮父PID相同、子PID不重复。计时器输出可以插入，其它相关事件的缺失、重复或乱序不能跳过。保留原T17的全部required/counts/panic检查；其它场景verify路径不变，cases.json原有未提交修改本轮没有改写。

`user/src/bin/waitcheck.rs`仅调整异常阶段的delay(3)：有限次yield不是状态同步保证。父在fork前保存自己的PID，子通过TASKINFO最多查询64次，确认对应父状态为TASK_WAITING后才执行unimp。未观察到则USER PANIC，使验收失败，不无限循环、不增加固定延迟。其它测试阶段的delay不在本轮修改范围。

当前内核fault和exit日志只有任务名、没有PID；验收器依据指定子PID的等待登记与对应恢复记录，并结合阶段内单一父子链核对关联，不能把日志当作独立证明故障指令来自某个PID的可信审计记录。没有为此改变内核日志ABI或添加通用日志框架。

## 实际验证与证据

WSL Ubuntu-C5-20.04/root，经`.local-evidence/t17-acceptance-run.sh`调用，nice19、CPU0、CARGO_BUILD_JOBS=1，独立target `/root/.cache/minios-t17-acceptance-20261003-target`。调用形式：`wsl -d Ubuntu-C5-20.04 -u root -- bash <worktree>/.local-evidence/t17-acceptance-run.sh <log> <command>`。原始命令输出及对应`.exit`均在`.local-evidence/t17-acceptance-logs/`。

| 命令 | 实际结果 | 日志 |
| --- | --- | --- |
| `python3 scripts/test_harness.py T17EvidenceTests`（修复前） | 退出1，四个方法中11个失败；无效日志被误接受 | regression-red.log |
| 同命令（初始修复后） | 退出0，四个方法通过 | regression-green.log |
| `python3 .local-evidence/t17-acceptance-check.py` | 退出0；旧真实日志通过，cause20和缺少阶段wait记录被拒绝，新QEMU T17通过 | real-log-and-qemu.log、tests/logs/T17.log |
| `make host-test`、`make fmt`、`make docs`（lifecycle-gates.py顺序调用） | 退出0；54 Rust、16 Python；22章/18实验/86文档/7 Mermaid通过 | gates.log |

新QEMU日志包含16条cause2，父登记等待→异常→exit=-11→同父返回子PID；退出状态、再次wait的ECHILD、单任务槽与逐轮页/实际堆断言均通过，末尾Frame14、heap57920恢复，最后全部Frame回收。直接调用同一test.run保留历史build/results.json，不把其中18场景的历史通过说成本轮全量结果。

回归另覆盖错误cause/exit、缺exit、重复resume、乱序、错误父/子PID、重复子PID、跨轮父PID改变、阶段边界缺失/重复、额外fault、USER/KERNEL PANIC。使用当前规则加载，不复制验收器实现。最终宿主检查包含新增边界用例，初始GREEN日志对应扩充前的用例集。

最终未提交差异保存在`t17-acceptance-logs/final.patch`（位于.local-evidence），基线/收尾差异、源码文件、未跟踪记录、测试日志及退出码的SHA256和时间保存为同目录`manifest.json`。新QEMU原始日志也复制为`T17-after.log`，避免后续运行覆盖证据。新报告和原审查报告分别保存哈希；原报告未修改。当前build/kernel.elf为T17测试构建，不是发布附件。

## 保留边界

不提交、不推送、不建PR、不发布、不合并main、不移动标签。T17无磁盘，不覆盖原build/fs.img；主仓库手动镜像SHA256仍为`05e3470688980223d43a202ef893a7c06d26005d7b212945b6825c11676d465d`。不重启WSL、不升级工具、不修改其它项目。此前审查记录不重写。

本轮未重跑全18QEMU、升级、L18、千轮压力，不开展跨进程fd或OOM矩阵。未验证不同异常cause、多核、取消等待、持续恶意日志伪造或64次轮询耗尽的目标运行场景；64次界限是测试失败保护，不是调度时延上限或实时性承诺。修复提高此日志格式下的验收可靠性，不能证明任意内核故障不存在。
