# 离线镜像结构检查与更新保护（2026-10-22）

## 设计与执行计划

用户授权继续自主开发；本轮使用 writing-plans、TDD 与系统化调试流程。
基线为 `50080d5` 加上一轮已验证的读取边界改动，保存在
`.local-evidence/fs-image-check-2026-10-22/baseline-source-manifest.json`。
第二批上传仍冻结为 `50080d5`，本轮改动不混入其 PR。

**目标：** 在离线更新读取不可信 inode 前，用只读字节解析验证固定 32 MiB easy-fs 镜像。
**架构：** `tools/fs-pack/src/check.rs` 独立于 easy-fs 的类型转换和缓存，
显式 little-endian 解码头部、inode、块引用、位图和目录项。CLI `fs-pack IMAGE --check`
只读检查；更新在独占临时副本创建后、挂载前检查同一副本，不自动修复源磁盘。
**技术栈：** Rust 标准库、现有 fs-pack 集成测试、独立临时镜像及既有升级验收入口。

选择只读检查优于自动回收疑似孤儿：未正常关闭的镜像可能包含仍打开但已删除的文件，
没有事务日志时不能猜测用户数据的归属。内核错误传播和日志文件系统另有设计成本，不在本轮修改。

- [x] 在正式 update 测试增加“位图已占用但无 inode 引用的块”负例，保存旧工具错误接受的 RED。
- [x] 增加固定格式检查器：头部/长度、inode 类型与大小、直接和两级间接引用、块独占与位图一致、
  根目录、目录名称/父关系/重复或循环引用、allocated inode 可达性。所有遍历有界，不按损坏字段无限分配。
- [x] 接入独立只读 CLI 和更新临时副本预检；保留更新的原有配额与原子替换检查。
- [x] 正式测试覆盖合法平面/分层镜像及各损坏类型，核对错误类别、非 panic 退出及原镜像字节不变。
- [x] 运行宿主、格式、文档检查；因修改更新路径，实际执行独立镜像 upgrade-test，并检查正常 Shell。
- [x] 独立审查、保存命令/退出码/源码与镜像哈希，更新 session_summary。

检查结果表示本格式结构一致，不证明掉电事务原子性、文件内容正确或设备健康。
扫描只适用于停止写入后的镜像；不自动检查两处原手动磁盘，不上传任何镜像。

## 失败复现与修复

`red-unowned.log`：临时镜像最后一个有效数据块的位图置 1，但没有 inode 引用该块。
旧更新工具仍以退出 0 更新应用，正式测试因此退出 101。它证明更新前缺少结构一致性门禁，
不证明正常 unlink 或写入存在泄漏。

新增 `check.rs` 显式读取普通字节，不在校验前形成 `DiskInode` 引用。
检查器约 200 行，无依赖、无通用框架；CLI 只读打开文件，更新检查的是其独占临时副本。
未修改内核、磁盘格式、共享工具和原镜像。用户操作说明见[离线检查设计](../design/offline-image-check.md)。

独立审查指出初稿忽略空闲 inode 的类型字段，而未来复用时会先形成 typed 引用再初始化。
`red-free-type.log` 用只读检查器确认非法空闲枚举值被错误接受，退出 101；
没有为复现而实际调用可能触及无效枚举的旧更新路径。现已检查全部 4096 个 inode 的类型，
其他活对象/所有权检查仍只针对已分配 inode。复审通过；审查本身没有运行构建或 QEMU。

## 实际验证

所有命令经过证据目录 `run.py`，保存完整命令、UTC 时间、退出码、源码差异指纹与原始日志。
使用 `nice -n 19 taskset -c 0`、单 Cargo 任务，当前 followup 工作区继续使用其专用
`/root/.cache/minios-fs-io-20261022` target，历史版本由升级运行器使用另一个临时 target。
没有缩短正式升级流程。

| 检查 | 结果 | 日志 |
| --- | --- | --- |
| 旧 updater 的未引用占用块 | 预期 RED，101；实际工具错误退出 0 | red-unowned.log |
| 初稿检查器的非法空闲 inode 类型 | 预期 RED，101；实际检查器错误退出 0 | red-free-type.log |
| `cargo test --locked -p fs-pack --test update -- --test-threads=1` | 最终 13 通过、2 个 helper 默认 ignored，退出 0 | green-free-type.log |
| `make host-test fmt docs` | 98 Rust、65 Python 检查通过；随后 fmt 需要换行，组合命令退出 2 | final-host.log |
| `cargo fmt -p fs-pack`、`make fmt docs` | 修正格式后通过，退出 0 | format-review.log、final-format.log |
| `make upgrade-test` | 8 次真实启动通过；两次离线应用更新保留原数据和目录树 | upgrade.log |
| `python3 scripts/test_memory_shell.py` | 正常 COW Shell 三条内存命令、29 项应用、测试控制符号缺席；退出 0 | normal-memory.log |
| `cargo run --locked -p fs-pack --release -- build/test-directory-shell.img --check` | 检查真实 QEMU 目录镜像通过 | check-qemu-directory.log |
| 同上，`build/test-memory-shell.img` | 检查真实 QEMU 普通镜像通过 | check-qemu-memory.log |
| `make fmt docs`、`git diff --check` | 最终文档与差异检查通过，退出 0 | delivery-check.log、diff-check.log |

宿主总数包括单独执行的两个失败注入 helper；默认列表仍 ignored。
正式负例包含头部、截断、类型、长度、非法/重复/未使用块引用、位图、不可达 inode、
名称编码/重复/终止符、目录循环和父关系，以及五项一级/二级间接表损坏。
每个 CLI 负例核对退出 1 和诊断类别，常规损坏矩阵还明确拒绝 panic；源镜像字节不变。

升级的两次旧内核启动来自 `v0.3.0` 提交 `15d93539c5d852d340eb0970c0ddef07d213eab0`。
它们的通用 run.json 环境配置字段不代表旧内核实现了 COW；以历史源码及 ELF 哈希为准。
其余六次升级启动与额外一次正常 Shell 启动使用当前源码。
生产运行差异指纹为 `694328c4b2e07a8dcda64255d84c6c467e35b22271ea31b34be65e1c72277788`，
base 为 `50080d5818f26197f944af2c5840944eecf33980`。文档编辑不改变该运行指纹。
`final-integrity.json` 已核对 9 次启动的源码、日志与 ELF 摘要；两个旧内核启动独立关联历史 SHA。
两份被检查的 QEMU 测试镜像与各自启动结束时摘要一致，证明检查未写入它们。
最终正常 ELF 为 `214dcd2f7cd2502afb53945869098d68d7abb96ca3cd1df32a67f2f2b59069f9`。
`delivery-source-manifest.json` 与源码/产物 ZIP 保存交付文件及原始证据，不包含镜像。

原手动磁盘状态未变：`mini-os-v04/build/fs.img` 仍不存在，
`mini-os-learning/build/fs.img` SHA256 仍为
`05e3470688980223d43a202ef893a7c06d26005d7b212945b6825c11676d465d`。

## 限制与发布边界

没有重跑完整 42 场景：新逻辑只在宿主打包/更新工具，内核源码沿用上一轮已做定向 QEMU 验证的读取边界修复。
没有运行 Miri、掉电恢复或设备故障矩阵，也没有验证任意主机架构/非固定镜像格式。
检查失败不自动修复；它不证明普通内容没有位翻转，也不让内核本身具备坏盘安全挂载能力。

本轮开发过程中，已按用户第二次时间点上传此前冻结的 `50080d5`，建立私有仓库 PR #4。
本记录及新检查器未包含在该 PR 中；其 CI 在创建时仍运行中，不把本地验证表述为远程通过。
