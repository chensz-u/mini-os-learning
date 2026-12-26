# 文件删除/statfs CI 集成与文档收尾（2026-10-05）

## 基线与执行范围

项目工作区为 `mini-os-v04`，本轮开始分支 `feat/v04`、HEAD `47aaa5afc63d80f4c1e86d426c294ab866f9f323`。已有文件删除/statfs 修改尚未提交，全部保留。[功能开发记录](2026-10-05-file-unlink-statfs.md)及其原始验收材料保持历史快照。本轮只调整工作流与必要文档，本地完成；未提交、推送、创建 PR、合并、发布或移动标签，未运行远程 CI。

检查了用户给定全局工作规则、README、当前 session summary、CI、接口源码和原验收记录；相关目录没有额外 AGENTS.md。新独立证据目录为 `.local-evidence/ci-unlink-statfs-closeout-2026-10-05/`，保存开始时 Git 差异/状态、298 项源码哈希、修改前文档/工作流 ZIP、手动镜像状态及 261 项既有证据/构建产物哈希。本轮证据目录被忽略，不进入 CI 上传列表。

## 时间预算与 CI 执行合同

`.github/workflows/ci.yml` 的当前 verify job 从 20 分钟调整为 60 分钟，historical job 仍为 15 分钟，历史标签矩阵和只读权限未变。依据是已有本地完整集合用时约 37 分 44 秒，其中 T37 实际目标启动约 22 分 22 秒；T37 单场景允许 1800 秒。原 20 分钟 job 预算不足以容纳这一真实本地工作量。60 分钟还需容纳环境准备、冷构建、宿主/格式/文档、旧镜像升级、两个普通 Shell 入口和证据上传，作为首次远程验证的预算，不保证不同 runner 的耗时。

T37 仍为 100 轮，原精确资源断言和完整默认集合保持原样；没有跳过场景、减少轮数、放宽断言或添加失败重试。预算调整不是性能优化，不能从时限修改推导执行加速。远程实际耗时及 60 分钟是否充足仍待对应提交的 Actions 验证。

当前内核 CI 在环境/宿主/格式/文档之后，依次执行：

```sh
make test
make upgrade-test
python3 scripts/test_file_shell.py
python3 scripts/test_memory_shell.py
```

后两项为新增的独立步骤，沿用默认成功条件，无 `continue-on-error` 或重试。它们不是 `make test` 的 cases.json 场景，必须单独运行；任一步非零退出使 job 失败，后续普通验证步骤不执行。最后的内存 Shell 入口构建普通默认 COW Shell、检查精确 26 项应用及测试控制符号缺席；文件 Shell 与内存 Shell 都使用专用测试镜像，不接触手动磁盘。本轮只检查入口接线，没有重新执行这两个 QEMU 入口。

## 证据上传范围

保留 `if: always()` 和 7 天保留期，目录上传改为显式类型与文件清单：`tests/logs/*.log`、`*.run.json`、`*.kernel.elf`，以及 `build/results.json`、T11/T34/T38 的 persistence JSON、`build/memory-shell-verification.json`、`build/fs-apps.manifest.json`。每次启动日志、元数据和对应 ELF 继续保留，包括升级和两个普通 Shell 的启动记录。

普通文件 Shell 现有输出没有独立的 build 验证摘要：使用 `shell-file-unlink.log/.run.json/.kernel.elf` 和 CI 步骤退出状态核对，不能把 QEMU 退出 0 的元数据单独当作全部 Python 验收已通过。内存 Shell 的 `memory-shell-verification.json` 在断言通过后生成，另保留 `memory-shell` 启动三件套。普通应用清单由最后的正常构建生成；如果前序失败，上传的清单可能来自失败前的场景构建，应结合步骤状态和启动元数据判断。

不上传 `.img`、手动磁盘、凭据、整个 build 或 `.local-evidence` 目录。失败时仍尝试上传已有诊断材料；job 因超时强制取消、runner 中断或上传自身失败时，不能保证 `always()` 步骤执行或上传完成。当前本地文件匹配证明路径有效，不等于未来远程上传成功。

## 文档与本地验证

README 开头更新为本轮已有本地 39 个唯一场景、42 次目标启动、70 项 Rust、54 项 Python，另有 6 次升级启动及两个普通 Shell 验证，并关联功能记录与本收尾记录。历史远程 CI 的 36 场景口径与本轮未提交/未远程执行状态分开描述，未批量更新历史报告。

`docs/design/syscalls.md` 增补 STATFS=1009、UNLINK=1010 的参数、返回/错误和 V1 契约，逐字段给出 112 字节、14 个 u64 的顺序、偏移及单位；说明名称删除与句柄寿命、最后引用回收、已删除对象仍占物理空间/逻辑配额，以及正常关闭与突然断电恢复的边界。内容依据当前 ABI/dispatch/fs 源码，不改变 M2 历史表。

本轮实际检查命令通过证据目录 `run.py NAME COMMAND...` 执行，记录 UTC 起止时间、cwd、环境、完整 argv、原始输出和退出码：

| 检查 | 实际结果与边界 |
| --- | --- |
| `python3 .local-evidence/ci-unlink-statfs-closeout-2026-10-05/check-workflow.py` | 退出 0；PyYAML BaseLoader 解析并拒绝重复 key，检查 job/命令顺序/成功条件/只读权限/历史任务未变和产物路径；Bash 语法及四个入口逐项失败的隔离桩模拟通过，未执行真实构建或 QEMU |
| `make docs` | 退出 0；22 课、18 实验、103 文档、9 个 Mermaid，链接检查通过；完成记录后再次检查 |
| `git diff --check` | 退出 0；本轮跟踪文件差异无空白错误，完成记录后再次检查 |
| `python3 .local-evidence/ci-unlink-statfs-closeout-2026-10-05/finish.py` | 退出 0；仅 3 项原文件（CI/README/syscalls）及本新增记录变化；261 项旧材料/产物、其他基线源码、原 session 字节前缀、两个手动磁盘状态及 HEAD 不变；完成记录后再次核对 |

现有环境没有 actionlint/yamllint，本轮未安装或升级工具；YAML 解析、局部合同和 Bash 模拟不等同于完整 actionlint 或 GitHub runner 验证。本轮没有改变内核、文件系统、用户程序或测试算法，因此不重跑完整 T37、39 场景、升级、宿主测试或两个普通 Shell。此前通过仅作为已有本地证据，其运行时间、源码及日志仍见功能记录，不能冒充本轮重新执行。

## 交付状态

收尾差异保存为独立证据，完整命令/退出码及最终校验写入 `commands.json`、`final-integrity.json`；使用中的 session summary 追加本轮状态并保留历史信息。远程 CI 尚未执行，上传、冷构建耗时和超时取消后的诊断保留仍未验证。交付可审查的本地 diff 后停止，不追加功能。

已核对运行代码指纹仍为 `5cae4f676f96fe54dd247a70cca180db570d61150764b4f6b8ad2c8d9a02ce37`，普通 ELF 仍为 `eb233e8777ae1b69a4ad40ee9855347b8d6f10172c6f61850f3523b6d6f35ef0`，清单 26 项；工作流单独记录新 SHA，不能把不含 YAML 的运行代码指纹当作 CI 配置未变的证据。主仓库 `build/fs.img` SHA256 仍为 `05e3470688980223d43a202ef893a7c06d26005d7b212945b6825c11676d465d`，本工作区手动镜像始终不存在。只更改工作流与文档，没有本轮新的目标系统通过结论。
