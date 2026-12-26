# 启动配置与实际构建绑定（2026-10-22）

## 范围与设计

基线 `3e77d988934e6760ad9fcf2e546c3301cd8e1823`；独立本地分支
`fix/run-provenance-20261022`，不改变待审 PR #5 的 head。
`scripts/test.py::boot` 原先从启动进程环境推断 fork 模式和编译轮数，
因此用当前运行器启动历史 v0.3 内核也记录成 cow。此前升级记录已明确这一限制。
这属于证据归属问题，不是内核 COW 故障。

采用构建完成后生成 `build/kernel.build.json` 的小型旁车文件，记录实际传给
构建的配置，并绑定 ELF 与 loader binary 两个 SHA256。启动前读取并验证，
将配置快照嵌入原有 run.json；不再用运行器环境冒充构建参数。
缺失元数据（包括历史版本）明确为 unknown；损坏或哈希不符明确为 invalid，
都不给出未经证明的编译配置。此文件不是签名，不能抵御同时篡改产物及清单。
不选择解析 ELF 私有符号或修改内核日志：前者依赖优化布局，后者会改内核行为。

## 实施与验证计划

- [x] 正式测试以真实小进程模拟启动；证明环境与构建不同、无历史元数据时误记。
- [x] 最小修改构建与运行器；覆盖缺失、损坏、ELF/bin 不匹配及构建后环境变化。
- [x] 宿主、格式、文档检查；实际 eager 场景、默认 COW Shell 及独立旧镜像升级。
- [x] 独立审查；保存命令、退出码、源码及运行产物哈希，核对手动磁盘。

证据目录 `.local-evidence/run-provenance-2026-10-22/`；旧日志已归档，历史通过不算本轮通过。
正常运行不使用手动镜像。保留运行时源码指纹的原有含义（启动时工作区），
本轮不声称它证明编译期间源码没有变化。

## 实际结果

本轮执行时间为 2026-10-22 北京时间 23:18—23:24 左右，精确 UTC 起止与命令
见证据目录 `commands.json`。RED：
`python scripts/test_harness.py LaunchConfigurationTests` 退出 1，3 项测试中
5 次断言失败（旧实现均错误记录 cow）；最小修复后同一命令退出 0。
`previous-runtime.zip` 保存覆盖前的历史证据，其中历史 v0.3 的
`upgrade-old.run.json` 确实把 fork 模式记为 cow；未改写旧材料。

| 本轮命令/入口 | 实际结果 |
| --- | --- |
| `make host-test` | 98 项 Rust、70 项 Python 通过；默认忽略的 fixture helper 不计入通过数 |
| `make fmt`、`make docs`、`git diff --check` | 均退出 0 |
| 证据目录 `eager.py` | 构建默认 eager T16 后，将运行器 `FORK_MODE` 改为 cow；真实 QEMU 通过，记录仍为 eager/verified |
| `make upgrade-test` | 独立临时镜像 8 次启动通过；2 次历史内核为 null/unknown，6 次当前内核为 cow/verified；数据及目录保留检查通过 |
| `python3 scripts/test_memory_shell.py` | 1 次普通 COW Shell 启动，cowdemo/heapdemo/vmstat 通过；29 项普通应用、无测试控制符号 |

共 **10 次真实目标启动**，原始 `.log`、`.run.json` 和对应 ELF 已独立归档。
当前源码运行指纹为基线 `3e77d98` 加差异
`f3274931047b2f08e58f7a8ca8270c951ccb7303958544eb2fc43c890bcdb1ed`。
所有当前启动均核对同一指纹，历史启动对应 `15d93539`。
构建使用 `/root/.cache/minios-run-provenance-20261022`，旧源码另用临时 target；
单任务、nice 19、CPU 0，未改变共享工具链。

独立审查未发现阻断问题，审查人未代替主执行者运行测试。
修改仅涉及构建/证据记录及正式回归，不改内核、文件格式或用户程序。
没有重跑完整 42 场景；T16、普通 Shell、历史升级用于覆盖此次入口变化。
PR #5 仍是原精确提交；本批保持独立本地分支，未上传，未复用 PR #5 CI。

## 边界

- `config` 是构建参数，不是“所有参数都在本次场景实际使用”的证明；尤其旧磁盘的外部应用仍需自己的应用/升级证据。
- `build_provenance.status` 的 verified 仅表示清单版本、字段及 ELF/bin 哈希一致，非签名认证。unknown/invalid 不再给出猜测配置，启动本身仍可执行并保存诊断。
- 当前执行仍要求同一 build 目录不被并发重建；旧实现的 ELF 归档在进程退出后复制，本轮不声称已解决并发替换问题。
- 未单独实测运行中改写清单；启动前快照的代码顺序已审查。
- `mini-os-v04/build/fs.img` 仍不存在；主仓库原手动镜像 SHA256 仍为
  `05e3470688980223d43a202ef893a7c06d26005d7b212945b6825c11676d465d`。
