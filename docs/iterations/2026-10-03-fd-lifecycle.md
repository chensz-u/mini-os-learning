# 跨进程 fd 生命周期目标系统验证

本轮补齐真实目标测试，未发现可复现的内核生命周期缺陷，因此没有修复fork、exec、exit或文件系统逻辑。新增T18独立磁盘场景，T17职责及前两轮修改保留。

## 基线与语义

工作区feat/v04，HEAD `dcaa45bae62611e40967f2fd9b78bd622b2ab71d`。开始时test.py、test_harness.py、cases.json、waitcheck.rs已有未提交差异，两个前轮记录未跟踪；未覆盖或提交。基线tracked差异保存在`.local-evidence/fd-lifecycle-logs/baseline.patch`，SHA256 `a842ba1ec0e6e297dd70129fd0790895d1b32be3bc8d56ac2bc67aa50862b73e`；未跟踪记录及最终文件另外保存哈希。已读README/session_summary及前两轮审查/验收记录，未找到额外AGENTS.md。

task.rs的fork克隆Arc文件表，共享OpenFile和偏移；exec替换地址空间/context，不修改文件表；exit清空自己文件表，关闭最后Arc引用。fs.rs的open每次创建offset=0的新OpenFile，权限由打开模式固定。syscall close只take调用进程自己的槽，open取首个空闲fd。教学系统没有dup、CLOEXEC或完整POSIX，按上述当前约定验收。

## 测试与协作

新增`user/src/bin/fd_lifecycle.rs`监督程序和`fd_exec_check.rs`专用exec程序。固定fd-data.txt包含abcdef，只在启动时创建/写一次；不逐轮新建文件。先成功exec一次，再读完整exec程序预热块缓存，关闭所有句柄后建立Frame和实际堆基线。

每轮验证以下组合，父阶段输出先于操作，断言失败会出现阶段、原因及USER PANIC：

| 阶段 | 具体断言与顺序 |
| --- | --- |
| fork共享 | 父读a，子继承fd读b、返回21且不close；父wait后读c |
| 独立open | 两个分别open的fd各读ab，偏移互不推进 |
| 父close/复用 | 父读a后fork；父关闭fd3、读得EBADF=-9，重新open仍fd3、读a后等待；子通过TASKINFO观察父Waiting，再从旧句柄读b、close、确认EBADF、返回22；父新句柄随后读b |
| 子close/复用 | 子旧句柄读b、close、EBADF，重新open同号读a、返回23；父wait后旧句柄仍读c |
| 成功exec | 子exec专用程序，直接用fd3读b、write返回EBADF、返回24且不close；父收取后读c |
| 失败exec | 子exec不存在程序得ENOENT=-2，旧fd仍读b、write返回EBADF、返回25；父随后读c |
| 父先exit | 监督进程关闭自己的引用并等待中间父；中间父先观察监督Waiting，再fork后代并exit31；后代有限查询自身parent=0后读b、权限仍只读、exit32而不close；监督收取中间父后有限查询只剩自身 |
| 最后引用与资源 | 每轮所有相关任务/句柄结束后，TASKINFO数量=1、无可收取子进程；Frame和实际heap与预热基线严格相等 |

所有协作查询最多64次，每次未满足才yield；没有固定延迟作为顺序保证，也无无限循环。直接waitpid有QEMU60秒总超时保护；这不是系统提供了等待超时。孤儿输出与内核exit32计数核对，孤儿不属于监督可wait的直接子；最后任务数量证明其结束，不假装监督收取了孤儿状态。

## 接入与验收

task.rs/main.rs只扩展CASE注册（分页、初始单应用、文件系统挂载和磁盘exec）；原生命周期实现未改。build.py新增两磁盘程序、嵌入监督程序；test.py为T18创建`build/test-T18.img`，支持1..64的MINI_OS_FD_ROUNDS，默认8。run.py启动前拒绝T18（含debug），windows.ps1接入CASE；README增加入口。正常shell应用列表保持原范围。

cases.json要求各阶段具体字节、错误码、退出码、子程序输出及内核退出次数；test.py另核对完整行计数、逐轮阶段顺序、唯一资源基线和每轮资源记录。USER/KERNEL PANIC、意外fault拒绝。test_harness.py正式增加run/debug保护及资源、缺阶段、错误内容/状态、字段后缀的负例；不提交完整目标日志。

## 实际命令与日志

统一经`.local-evidence/fd-run.sh`调用，WSL Ubuntu-C5-20.04/root，nice19、CPU0、CARGO_BUILD_JOBS=1；独立target `/root/.cache/minios-fd-lifecycle-20261003-target`。所有原始输出和.exit保存在`.local-evidence/fd-lifecycle-logs/`。辅助脚本位于忽略目录，正式回归用例位于scripts/test_harness.py。

| 命令 | 结果 | 日志 |
| --- | --- | --- |
| `python3 scripts/test_harness.py HarnessTests.test_file_probes_reject_manual_run_before_launch HarnessTests.test_fd_probe_rejects_debug_before_launch`（接入前） | 退出1，T18普通/debug两项预期RED：未抛SystemExit | entry-red.log |
| `env MINI_OS_FD_ROUNDS=1 python3 .local-evidence/fd-check.py` | 退出0，最小smoke通过 | smoke.log、T18-smoke.log |
| `python3 .local-evidence/fd-check.py` | 退出0，同一次目标运行8轮通过 | full.log、T18-full.log |
| `cargo fmt -p mini-os -p mini-user` | 退出0，仅格式调整 | format.log |
| `python3 .local-evidence/fd-regression.py` | 退出0，实际T16/T17回归通过，并验收8轮真实T18日志 | regressions.log |
| `python3 .local-evidence/fd-final.py` | 退出0，最终格式化源码/完整行验收器下T18再跑8轮，随后host-test/fmt/docs通过 | final.log、T18-final.log |

最终host-test为54项Rust、18项Python（运行器10、fs更新3、构建5）；docs为22章/18实验/87文档/7 Mermaid。新增完整行/阶段收尾校验及格式整合后重跑T18，未重复完整场景集合；最初8轮和最终8轮日志分别保留。各通过命令.exit为0，入口RED退出1。最终构建产物是T18测试ELF，不是发布包。

`.local-evidence/fd-lifecycle-logs/final.patch`保存累计tracked差异；`manifest.json`记录HEAD、Git状态、基线/最终差异、前两轮记录、源码/目标日志/命令及退出码文件的SHA256和时间。新源码文件也单独保存内容快照，避免只依赖不包含未跟踪文件的git diff。原始T16/T17目标日志保存为独立快照；历史build/results.json保留，未作为本轮全量结果。

smoke后进一步用Waiting查询保证监督先关闭引用再创建孤儿，完整8轮覆盖该加强版本。新增完整行规则随后对同份实际日志重新验收，不为规则/文档重复启动T18。8轮实际资源为Frame14、heap75904，每轮严格恢复，最终Frame全部回收。页数、fd号复用、任务数及heap各自记录，没有误差放宽。堆结果支持该受控场景没有累计句柄泄漏，未加Arc对象计数，不能证明任意文件缓存或全系统堆无泄漏。

## 边界

本轮不提交、不推送、不建PR、不发布、不合并main、不移动标签，不改变Rustlings/共享工具，不重启WSL。手动主仓库build/fs.img摘要保持`05e3470688980223d43a202ef893a7c06d26005d7b212945b6825c11676d465d`；测试盘独立，程序/图片/日志不上传。

未重跑全部19场景、upgrade、L18、千轮压力；历史完整18集合仍留在build/results.json，不等于新版本全量通过。本轮未扩展dup/pipe/unlink/COW/OOM矩阵；只读fd权限测试不代表所有模式继承。失败exec只覆盖ENOENT，不覆盖新OOM路径。未强制触发64次协作查询耗尽，未验证多核、设备错误/损坏盘及长时压力。
