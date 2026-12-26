# 分层目录、路径解析与进程 cwd

开始时间：2026-10-05 14:32 UTC（北京时间 22:32）。本地验收完成：2026-10-06 04:06 UTC。GitHub PR #3 首轮检查于 2026-10-06 10:37 UTC 超时，修正后等待复跑结果。

## 基线和边界

工作区 mini-os-v04，分支 feat/v04，HEAD `47aaa5afc63d80f4c1e86d426c294ab866f9f323`。此前文件删除/statfs、CI 收尾未提交改动全部保留；原记录维持历史口径。开始源码指纹 `5cae4f676f96fe54dd247a70cca180db570d61150764b4f6b8ad2c8d9a02ce37`。原源码清单、完整差异和未跟踪源码在 `.local-evidence/directory-path-cwd-2026-10-05/baseline.json`、`baseline.diff`、`baseline-source.zip`。

本轮仅本地；没有提交、推送、PR、合并、发布或移动标签。使用 Ubuntu-C5-20.04 既有工具链、单 CPU、nice 19、单构建任务；当前与旧源码 target 独立，所有运行使用测试镜像。工作区手动 build/fs.img 开始不存在；主仓库原镜像 SHA256 `05e3470688980223d43a202ef893a7c06d26005d7b212945b6825c11676d465d`。

## 设计与实现

见 [目录设计合同](../design/directory-path-cwd.md)。保持磁盘布局，非根目录持久保留真实父 inode；路径逐分量解析，不能消去未查找的点分量。cwd 由任务保存，fork 继承、exec 保留、退出释放；rmdir 忙状态按存活任务 inode 身份判断。

easy-fs 提供目录创建、类型/父查询、空目录删除和完整回收；fs-pack 检查全树配额及父关系，更新原子保留子树。统一路径用于 open/unlink/exec；新 typed 枚举和 cwd ABI 保留旧 READDIR/FileInfo、STATFS V1 布局。Shell cd 内建在创建管道/重定向目标前拒绝不支持组合；正常新增 mkdir/rmdir/pwd。

## RED 与定向证据

旧源码独立构建 QEMU：`baseline-qemu-red` 命令退出 1（预期 RED），日志实际 MKDIR=-38，USER PANIC，任务退出101；不是已有功能的内核故障。精确测试源码、旧源码 ZIP、ELF 和原始日志保存在证据目录的 baseline-src/tests/logs/directory-red.* 及 baseline-red.expected.json。

宿主初始 mkdir 失败与更新全树配额失败分别见 foundation-host-red、foundation-update-red。初始宿主 RED 测试源码是根据工具 patch 重建，已显式标注，不能称作运行时冻结。

集成尝试中的测试错误（错误 fork 注入操作号、误猜非法 ELF errno）和宿主 helper 输出匹配问题均保留；分别修正测试，未据此更改调度或 ELF 加载机制。

## 验收结果

最终 `make test` 使用独立 target `/root/.cache/minios-directory-path-cwd-2026-10-05-current`、`nice 19`、CPU 0、单构建任务；`FORK_MODE`、`MINI_OS_ROUNDS`、`MINI_OS_FD_ROUNDS` 均未设置，故采用各场景默认值。命令退出 0，42 个场景全部通过，含 46 次新目标启动；T14=1000、T18=8，T40=100 轮。T02 预期 panic 与 T07 持续运行观测保留。完整记录 `directory-full-suite03.log/.command.json`；T40 最终日志包含100条逐轮占用状态和100条资源恢复事件，失败注入与同操作恢复由 T40 验收器检查。

`.local-evidence/directory-path-cwd-2026-10-05/check-results.py` 逐项确认场景集合、结果无缺失/重复、源码指纹、启动配置、每次 ELF 与原始日志哈希，退出为 `42 unique scenarios /46 fresh target boots /source ELF log config linkage PASS`。T11 使用独立 boot1/boot2 元数据而非聚合 `.run.json`，完整性检查按其实际记录格式分别校验；不以该元数据布局差异跳过启动校验。

本轮额外完成 `make upgrade-test`（6次独立升级启动，退出0）、`scripts/test_file_shell.py`（退出0）、`scripts/test_directory_shell.py`（退出0，两次启动并验证同一临时镜像上的路径/目录持久化）及 `scripts/test_memory_shell.py`（退出0）。最后普通内存 Shell 产物清单为29项；包含 `shell,mkdir,rmdir,pwd`，不含 T39—T41 专用测试程序。正常 Shell 中 `cowdemo`、`heapdemo`、`vmstat` 的现有严格验收通过。每条命令的时间、环境和退出码在证据目录对应 `.command.json`；测试入口运行日志在 `tests/logs`，QEMU 每次启动的日志/元数据/ELF 在 `tests/logs/attempts`，结果摘要在 `build/results.json` 与 `full-suite-integrity.json`。

最终本地门禁：`make host-test`、`make fmt`、`make docs`、`git diff --check` 与 `scripts/check-ci.py` 全部退出0。以下 GitHub Actions 首轮在 PR 上传后执行，详见本记录末尾；本地检查不能替代远程结果。

完整运行中先后保留并修正的可复现问题：正常 Shell 在固定用户栈中为命令管道和八条历史分配过多栈空间，连续两次实际 QEMU 运行出现用户栈越界；只将 history 存储移入进程静态 `.bss` 并将 execute 设为不内联后，正常目录 Shell 双启动实测通过。初次全回归的 T40 编译失败是新测试调用参数及缺失逐轮占用证据，非内核缺陷；修正为每轮记录目录/inode/cwd、逻辑字节、空闲块/inode、打开句柄及任务，再以完整新回归验收。失败运行与日志均留存在证据目录，不用旧日志替代最终结果。

完成完整套件后，暂存前的 `git diff --check` 发现新增 `scripts/test_file_shell.py` 有一个行尾空格。移除该空格后重跑该专用 QEMU 入口，通过；其记录源码指纹为 `3b8bed7e5ed6ffc27224702f5d3b8364a62e20e8c86b3868b5bc843e0fdc8408`。它与完整套件使用的 `2403c928b58ca39a16729b59890c8948e429f4cc4bc6b31ddcc0c3a9c6767811` 仅差这个空白字符；内核、Rust 和测试逻辑未变。故完整套件证据保持原哈希，专用文件 Shell 结果则关联清理后的源码指纹。

主仓库手动镜像 SHA256 仍为 `05e3470688980223d43a202ef893a7c06d26005d7b212945b6825c11676d465d`；本工作区手动 `build/fs.img` 仍不存在。正常 Shell 的最终构建检查通过，测试专用故障注入控制不进入普通应用清单；未执行学生试用、远程 CI、突然断电恢复、全局堆耗尽及完整 POSIX 验证。源码/日志/ELF/启动参数汇总于 `.local-evidence/directory-path-cwd-2026-10-05/full-suite-integrity.json`，最终快照及原始产物见同目录 `integrated-source-manifest.json`、`integrated-source.zip`、`integrated-artifacts.zip` 和每命令日志/元数据。

## PR #3 首轮 CI 与宿主测试并行修正

PR：<https://github.com/chensz-u/mini-os-learning/pull/3>，首轮 Actions run `37440777364`。两个历史版本 job 均通过；主 `verify` job 在 90 分钟后超时。Actions 日志显示 `cargo test --locked -p mini-abi -p learning-core -p fs-pack` 的目录集成测试中，`allocation_exhaustion_is_atomic_and_freed_inode_can_retry` 与 `both_directory_index_levels_and_inode_reclaim_exactly` 同时运行超过 60 秒；失败注入场景和 QEMU 主矩阵尚未开始，因此无测试日志产物可上传。

根因是 `fs-pack` 同一测试二进制默认并行运行多个 easy-fs 场景，而它们共享进程级 `BLOCK_CACHE_MANAGER`；目录操作可在持有缓存锁时再次请求管理器，`sync_all` 则持有管理器锁等待缓存锁，形成锁顺序反转。对照复现：两个压力用例单独串行运行分别耗时 6.26 秒和 10.39 秒；默认 7 项目录测试在本地 15.56 秒通过；这并未复现并行卡死，但 CI 日志确认其并行执行与卡住事件吻合。为避免依赖调度时序，`make host-test` 将 mini-abi/learning-core 与 fs-pack 分开执行，并将 fs-pack 的所有 harness 测试串行化；所有断言和用例数量保留。

新增 `scripts/test_build_outputs.py::test_fs_pack_host_tests_serialize_shared_block_cache_use`，先在旧 Makefile 上 RED（退出1，日志 `.local-evidence/directory-path-cwd-2026-10-05/ci-host-serialization-red.log`），修改后 GREEN。完整 `make host-test` 随后通过（退出0，日志 `ci-host-serialization-green.log`；7 个目录测试串行完成 14.15 秒，入口检查 7 项通过）。串行化使用 `cargo test -- --test-threads=1`，不更改 easy-fs 内核/文件系统功能，也没有删减压力测试。

该修正确认后已作为 PR #3 的后续提交推送；完整 GitHub Actions 复跑状态以 PR 页面为准。本地后续命令和原始日志仍放在本轮证据目录。首轮 90 分钟取消发生在 `upload-artifact` 之前，workflow 的 `always()` 上传步骤虽执行，但找不到场景日志；不把缺少上传包描述为测试通过。

## 残余限制

不提供突然断电一致性、日志文件系统、符号链接、硬链接、rename、权限用户组或完整 POSIX。旧内核读取新目录树不承诺支持。目录高水位空间保留，测试预热后比较；删除目录本身回收全部块。窄 disk allocator 注入不能代表全局内核堆 OOM 覆盖。
