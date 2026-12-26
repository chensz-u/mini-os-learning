# 普通目录 Shell 验收合同修复（2026-10-22）

## 基线与问题

基线为本地缓存同步修复提交 `af66fba825bc0d2a30ee2f57740dc5ccadd7daba`。
本轮只修改普通目录 Shell 的 Python 验收逻辑、正式回归和宿主测试入口，
不修改目标内核、用户程序或磁盘格式。

对本日真实 QEMU 第二次启动日志做最小变异后，原验收器错误接受：

- cwd `/saved/sub` 改成 `/wrong/saved/sub`。
- 文件内容 `persistent-content` 改成 `wrong-persistent-content`。
- 任务退出字段 `exit=0` 改成 `exit=01`。

原因是输出与退出状态使用子串匹配。另一个独立问题是使用 Python `assert`
执行安全门禁：`python3 -O` 下，缺失内容、非零阶段退出、重复 PID、异常诊断、
应用清单错误及重启磁盘变化的断言都会被移除。
这是验收器会接受无效证据的问题，不代表真实目录、cwd 或文件数据已经出错。

## 修改与验证方法

使用局部 `require` 明确抛出 `AssertionError`，不依赖解释器是否保留 assert。
核对完整提示符序列、对应阶段内的完整输出行、退出码字段边界、任务/阶段先后顺序，
并要求结束标记只出现一次且属于 shutdown 阶段。普通应用清单和重启磁盘哈希检查同样保留。
没有清洗日志或放宽原有的 panic、fault、timer/pipe 诊断拒绝条件。

扩充既有测试 `scripts/test_directory_shell_acceptance.py`，保留原第一阶段与重启阶段用例，
新增独立的小型重启日志，在普通模式与 `-O` 两种解释器模式下验证正例和 13 类负例；另隔离验证 main 入口的
应用清单、只读重启哈希门禁。外部构建和 QEMU 在这两个宿主入口单测中被替换，
不能把它们描述成实际启动验证。测试已接入 `make host-test`。

旧实现 RED：4 个测试方法中累计 20 个失败子例，命令退出 1。
初次修复后同一命令 GREEN：4 个测试方法通过，退出 0。
只读审查随后发现新匹配会忽略同程序的额外错误退出记录，以及修改时遗漏了原第一阶段测试。
恢复既有测试，并补充 `exit=01` 后紧跟 `exit=0` 的负例后，`review-red.log`
记录普通和优化模式各一次预期失败。现改为收集同程序所有退出字段，要求恰好一条且完整等于
阶段状态；`review-green.log` 的 5 个测试方法通过，退出 0，二次审查未发现阻塞项。
两份本日真实 QEMU 目录日志在两种模式下重新校验共 4 次通过，详见 `review-real-logs.log`。
实际优化模式 Shell 入口结果将在执行完成后追加，宿主日志复验不替代目标系统启动。

## 证据与边界

本地证据目录 `.local-evidence/directory-shell-contract-2026-10-22/` 保存修改前源码/产物快照、
正式 RED/GREEN 的日志、参数、时间和退出码。最初真实日志变异结果另在
`.local-evidence/cache-sync-2026-10-22/directory-acceptance-initial-probe.json`，保留原始文件。
缓存修复的完整回归在单独冻结副本运行；它没有包含这次新增的 Python 验收修改，
两份证据不能混称为同一份源码验证。

本次没有审查所有 Python 工具在优化模式下的行为，没有增加目录功能或进行远程合并。
上传仍按用户指定的两个时间点执行，仅上传已完成且经过适用验证的提交。

## 最终实际验证

命令均由本地证据目录中的 `run.py` 保存参数、源码指纹、时间及退出码，
固定工具链、独立 target、单构建任务与低优先级设置沿用首轮。
没有同时运行两套构建或 QEMU。下表是本次执行结果，不是沿用历史通过记录。

| 命令/检查 | 结果 | 原始记录 |
| --- | --- | --- |
| `python3 scripts/test_directory_shell_acceptance.py` | 初始 RED 20 个失败子例；审查补充 RED 2 个失败子例；最终 5 个测试方法通过 | `red-acceptance.log`、`review-red.log`、`review-green.log` |
| `python3 -O scripts/test_directory_shell_acceptance.py` | 5 个测试方法通过，包括保留的原两个阶段覆盖 | `optimized-unit.log` |
| 两份真实日志在普通与优化模式下重新校验 | 4 次通过 | `review-real-logs.log`、`real-log-recheck.json` |
| `python3 -O scripts/test_directory_shell.py` | 实际 QEMU 两次启动通过；写入关闭后同镜像只读重启哈希相同 | `optimized-real-shell.log`、对应 `.command.json` |
| `make host-test fmt docs` | 退出 0：91 项 Rust、65 项 Python 检查通过，108 篇文档链接有效 | `final-host-checks.log`、`host-counts.json` |
| `git diff --check` | 退出 0 | `final-diff-check.log` |
| 启动、产物、磁盘关联检查 | 两次新启动与当前源码一致；29 项普通应用逐一核对；正常 ELF 无测试控制符号；手动磁盘未变 | `delivery-integrity.json` |

Rust 默认列表中有 2 个 ignored 的子进程 fixture helper，测试入口仍保留其原有调用方式，
不把 ignored 计入 91 项通过。原 `NormalDirectoryShellTests` 类与提交基线的 AST 完全一致，
比对记录为 `legacy-preservation.json`。最终普通 COW Shell ELF SHA256 为
`e116164b9c8110111de2ea933913341d26167527251d2c79740bbf39707528ec`。
当前源码/应用/日志快照及哈希见 `delivery-source-manifest.json`、`delivery-artifacts.zip`。

此前缓存修复的完整默认集合已通过 42 场景 / 46 启动，见缓存修复记录；
本次 Python 修改之后没有再运行整个集合，因为目标代码未变，已运行实际受影响的入口。
没有扩大到其他 Python 验收器的优化模式审查，没有重新执行旧镜像升级矩阵或声称远程 CI 已通过。
