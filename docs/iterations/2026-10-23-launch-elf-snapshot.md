# 启动 ELF 归档快照（2026-10-23）

基线 `7492eb4b5b075442e668e655d36234d2aed4da25`，独立本地分支
`fix/launch-elf-snapshot-20261023`。PR #6 精确基线三项 CI 已成功，仍是草稿，
没有自动合并授权；本批不修改它的 head。

## 问题、方案与计划

`boot` 在启动前计算 ELF 哈希，却在子进程退出后从原路径复制 ELF。
若运行期间原文件被覆盖或删除，归档会与记录的启动哈希不符，或来不及保存
运行记录就因复制失败退出。这是运行证据问题，不是内核内存管理故障。

最小方案：启动前读取一次 ELF 字节，哈希和归档都使用这份快照；T24—T27
的符号检查改用归档文件。保留原始 QEMU 命令、输出断言和磁盘路径，
不搭建构建锁框架，不把整个并发构建环境视为已隔离。

- [x] 正式回归：真实小进程运行中覆盖/删除 ELF，含非零退出与超时；保存 RED。
- [x] 最小修改并跑同一回归；无 loader 的运行不应把上次 ELF 混入归档。
- [x] 宿主、格式、文档；实际 T24 保护异常、T07 live timeout 和普通内存 Shell。
- [x] 独立审查；冻结源码、命令/退出码/原始日志/ELF 哈希与磁盘核对。

证据目录 `.local-evidence/launch-elf-snapshot-2026-10-23/`，旧运行材料已归档。
本批不重新宣称 PR #6 的完整远程 CI 是当前改动的验证。

## 实际执行与证据

本轮实际执行于北京时间 2026-10-23 00:12—00:18，精确 UTC 时间和退出码见
`commands.json`。原始日志保存在同名 `.log`，源码及运行材料分别独立归档。

| 检查 | 结果 |
| --- | --- |
| `python scripts/test_harness.py LaunchElfSnapshotTests`（修复前） | 退出 1：4 项中 2 fail、2 error；覆盖后归档错内容，删除后 FileNotFoundError，无 loader 时误归档旧 ELF |
| 同组加 `LaunchConfigurationTests`（修复后） | 退出 0，7 项通过 |
| `make host-test` | 98 项 Rust、74 项 Python 通过，默认 ignored fixture 不计通过数 |
| `make fmt`、`make docs`、`git diff --check` | 均退出 0 |
| `make test CASE=T24` | 退出 0，真实保护异常及归档 ELF 的符号校验通过 |
| `qemu_mutation.py red` | 预期退出 1：基线运行器通过 T07 输出验收，但归档 ELF 与启动哈希不符 |
| `qemu_mutation.py green` | 退出 0：相同 T07 内核、相同启动后替换刺激，归档保持启动快照 |
| `python3 scripts/test_memory_shell.py` | 退出 0，普通 COW Shell 三条内存命令、29 项应用及无测试控制符号检查通过 |

共 **4 次目标启动**，其中 1 次用于真实 RED，另外 3 次通过当前验收。
两个 T07 均保留 observed-live 语义：3 秒观测后主动终止 QEMU，run.json
记录 `exit=-9, timed_out=true`，不能解释为目标自然退出。RED 的失败来自
额外的归档关联断言，未通过放宽场景断言实现 GREEN。

T07 实验复制 ELF/bin/清单到独立临时目录，在真实 Popen 返回后覆盖该副本
的 ELF；QEMU 实际加载的 bin 未改变。对照使用同一次构建，不重新编译；
旧运行器从基线 `7492eb4` 提取。临时目录没有 Git 信息，所以这两个 run.json
源码字段为空；对应 comparison.json 记录原构建源码指纹、字节哈希及单次
刺激次数，不能把临时目录冒充源码仓库。
当前 T24 与普通 Shell 指纹为 `7492eb4` 加
`e38855fb641207b817b03c448c86ff913350377ff236e7ab32041013c8de2577`。

独立审查未发现限定范围内的阻断问题；审查者未重复运行构建。
未重跑完整 42 场景或旧镜像升级：没有改构建、磁盘或 ABI，T24/T07/Shell
覆盖正常退出、预期保护异常及 live timeout 的实际归档路径。
保留普通 COW Shell 产物。构建 target 为
`/root/.cache/minios-launch-elf-20261023`，单任务、nice 19、CPU 0。

## 剩余边界与交付

- 只冻结启动前读取到的 ELF 字节；`build_configuration` 仍另外读取 ELF
  检查清单，启动前并发替换可能令清单与快照不同。loader bin、外部磁盘应用
  及整个源码工作区也没有冻结，不能宣称支持并发重建或完整事务性启动。
- 已验证运行中替换的归档保持和正常 T24 的符号检查；未单独构造“运行中替换
  ELF 且执行保护异常符号检查”组合刺激，传入归档路径经源码审查。
- 硬终止运行器自身、宿主掉电、并发使用同一个场景日志名未覆盖。
- 原主仓库手动镜像仍为 SHA256
  `05e3470688980223d43a202ef893a7c06d26005d7b212945b6825c11676d465d`；
  `mini-os-v04/build/fs.img` 仍不存在。
- 本批仅本地保留，不修改 PR #6 的冻结提交，不创建重复待审 PR。
