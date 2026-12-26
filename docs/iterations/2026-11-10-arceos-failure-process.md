# 2026-11-10：ArceOS 异常隔离、分配回滚与进程管理

## 基线

工作区 `mini-os-arceos`，分支 `migrate/arceos-20261109`，HEAD 为 `4758ebb38997ddb49a467ed3b4505db259b799b9`。本轮从 06:18:09 UTC 开始，承接同日首个用户态阶段。此前全部未提交修改保留；没有提交、推送、合并、改标签或恢复定时任务。

`.local-evidence/arceos-failure-process-2026-11-10/baseline.json`、`baseline-source.zip`、`baseline.patch` 保存 Git 状态、361 个源码路径、差异和磁盘基线。`previous-runtime/` 归档上轮产物，不计为本轮通过。

底座仍固定 ArceOS v0.2.0 `7e52baa8bed7a9dbfc59acfb9e07d3f71551d651`，但本轮增加了本地补丁。`migration/arceos/patches/` 保存 10 个修改路径的补丁及原始/修改后哈希；构建只应用匹配补丁，拒绝覆盖其他编辑。axcpu 0.2.2 改为本地副本，来源、作者、许可及两处异常分流修改见其 `UPSTREAM.md`。

## 已复现的问题与修复

### 用户非法指令关闭整个迁移内核

真实用户程序执行非法指令后，底座报 `Unhandled trap Exception(IllegalInstruction)` 并 panic。程序并未被独立回收。证据为 `illegal-red.{json,log}` 和 `illegal-red-runtime/`。

固定 axcpu 原本没有通用用户异常回调。本地副本增加只接收用户同步异常的回调，系统调用和页异常保持原分流。非法指令和越权 CSR 退出 -4；32 位及压缩断点退出 -5。八轮中每次异常后均继续运行后续正常程序并恢复资源。

`supervisor-negative/` 是单独构建的内核态非法指令对照：仍产生 panic，普通验收器明确拒绝。该次 QEMU 退出码为 0，不能据此称为通过；这是符合预期的内核失败证据。

### 页分配失败被忽略，映射失败遗漏释放

旧 `axmm` 预分配循环在 `alloc_frame` 返回 None 时继续执行，部分栈页缺失也会返回成功；页表映射失败则遗失刚分配的数据页。真实 12 点矩阵中，只有根页表失败点符合预期，其余 11 点出现错误类别、错误成功或资源不恢复，累计遗留 3 页。原始输出在 `allocation-red-runtime/`。

补丁在数据页失败时撤销此前叶映射；映射失败时先释放当前页，再撤销已映射数据页。临时页表随未发布地址空间销毁。后端错误通过调用层返回 NoMemory。`page-green-runtime/` 验证同一旧路径；正式审计另保留 7 点 `axmm` 回归，跨 2 MiB 分支装载三个页，失败后资源精确恢复，成功重试跨页读写 `abcdef`。

迁移层没有继续依赖不可恢复的 MemorySet 树节点分配，新增 `memory.rs`：用 `try_reserve_exact` 预留页记录，以 ArceOS 页分配器和 PageTable 管理用户内存。失败时销毁完整临时地址空间，页表先于数据页释放，没有增加第二套页分配器。

### 任务内核栈 OOM 直接 panic

在真实内核栈分配点注入失败，旧路径报 `memory allocation of 65536 bytes failed`，见 `task-red-runtime/`。

底座 GlobalAlloc 改为按接口约定返回空指针，使 fallible 接口可以返回错误。任务栈、入口闭包、Completion、扩展和调度包装都在发布前准备；任务入口和包装分别使用 fallible 分配。旧不可恢复调用仍保持分配错误处理，未将全系统所有分配统一改写。

初始装载及准备路径的 12 个页分配点、5 个字节分配点逐个触发并返回 ENOMEM；每点检查页数、实际堆、既有控制映射内容和成功重试。真实用户 fork 中再次覆盖同样 17 个分配点：父进程收到 -12、进程表仍只有父进程、页和堆不变，随后第二次 fork 成功并收取子进程。

### 尚未执行的任务闭包需要归还所有权

原任务用裸指针保存入口，取消尚未执行的任务不会释放该闭包。新入口取出所有权后执行；取消时析构未取出的闭包。

`capture-red.json` 记录受控回退：只移除新增的取消释放分支，实际析构计数为 0，预期 1；随后按字节恢复源码并核对哈希。这是模拟旧清理行为，不冒称运行完整历史提交。正式审计覆盖成功准备后取消、入口分配失败、调度包装分配失败，捕获资源均恰好释放一次。

## 新增进程管理

通过上述失败路径后，继续接入 8 项进程表和 eager fork。FORK=220、WAITPID=260、WAITPID_BLOCK=1004 沿用已有编号。260 保留非阻塞 EAGAIN，1004 使用底座 WaitQueue 真正睡眠；EXIT 仅结束当前任务。

目标程序覆盖：指定子进程、任意子进程、7 个子进程占满剩余槽位、满表返回 EAGAIN、优先收取指定子进程再收取其他子进程、预先退出、非法指令子进程、坏状态指针保留记录、父先退出后的孤儿回收。父进程检查自己的数据仍为 73，子进程将独立副本改为 99。异常子进程状态 -4、正常子进程状态 37、父进程状态 23 均在对应事件链内验收。

子进程通过 TaskInfo 的有限次查询确认父进程的底座任务确实 Blocked，才结束。观察使用弱任务引用，避免影响退出回收；不以固定延迟或用户 wait 重试冒充阻塞。预先退出与孤儿阶段不要求该观察。状态写回检查完整地址范围和 USER/WRITE 权限，失败不移除退出记录。

本轮发现准备失败析构会通知进程事件，因此 fork 在完成内存复制后释放进程表锁，再准备任务；整个单核发布事务仍由短暂的底座抢占/IRQ 保护覆盖，避免析构回调再次取得同一表锁。

机制与接口说明见 [PROCESS.md](../../migration/arceos/PROCESS.md)。这还不是旧系统的完整进程兼容层，exec 尚未迁移。

## 验证与证据

普通入口包含 97 个用户隔离探针，以及进程阶段的 154 个用户任务，共 251 个用户任务。进程阶段先预热普通等待与最大容量，再执行八轮、每轮六个场景。审计入口额外启动 17 个父进程和 17 个成功重试后的子进程，共 285 个用户任务。未发布的分配失败任务不算目标程序启动；另有原基础内核线程和抢占观察线程。

各阶段精确比较页数及实际堆字节数，没有误差区间。队列预热会保留容量，进程阶段单独建立基线；不把预热前后差异直接解释为泄漏，也不把页数恢复替代实际堆检查。

|命令或实验|结果与原始证据|
|---|---|
|`python3 migration/arceos/check.py --allocation-audit`|异常、分配、取消、进程及真实 fork 失败矩阵；`audit-delivery.{json,log}`、`audit-delivery-runtime/`|
|`python3 migration/arceos/check.py`|普通迁移内核；`normal-delivery.{json,log}`、最终 `build/arceos` 与 `normal-delivery-runtime/`|
|`python3 -m unittest discover -s migration/arceos -p 'test_*.py' -v`|21 个正式宿主测试；`host-delivery` 和收尾记录。负例覆盖事件缺失、重复、错序、跨轮、PID、cause 完整字段、资源、触发/重试、阻塞证据和构建模式|
|`cargo fmt --manifest-path migration/arceos/Cargo.toml -- --check`|迁移源码格式；收尾命令记录|
|`make fmt`、`make docs`、`git diff --check`|项目适用格式、链接和差异检查；收尾命令记录|
|补丁重放|从固定 Git blob 构造独立目录，应用正式补丁并核对哈希；重复执行幂等，其他编辑不会被覆盖，正式宿主测试维护|
|内核异常对照|独立 target，内核 panic 被普通验收拒绝；`supervisor-negative/result.json`|
|正常构建控制检查|正常 ELF 不含分配注入状态或测试标记；`normal-control-check.json`|

命令经已有 WSL Ubuntu-C5-20.04 执行，nice=19、CPU0、单构建任务。当前审计、普通构建、取消回退及内核异常对照分别使用独立 target。每次重要运行前归档旧日志和 ELF；各 JSON 保存实际命令、退出码和 UTC。

接入中发生的编译/工具错误也保留：axhal 未重新导出新回调、linkme 新段缺失导致链接范围错误、任务扩展宏替换范围过大、指针方法泛型参数错误、Windows shell 脚本 CRLF。它们没有被算作目标系统通过。首个进程探针在未接入 fork 时返回 ENOSYS、退出 131，属于新增功能的预期 RED。另一次真实进程运行完成但旧验收器尚不认识新阶段，单独保留在 `process-first-runtime/`，不描述成内核失败。

最终源码、补丁、上游修改清单、ELF/bin、用户 ELF 归属和磁盘状态由 `final-integrity.json`、`final-source.zip`、`final.patch` 关联。上轮 54 项公共 Rust 测试对应的 learning-core/mini-abi 没有修改，可作为仍有效的历史证据；本轮不冒称重新运行了旧 MiniOS 全套检查。

最终审计启动于 07:02:40—07:02:56 UTC 完成，普通构建及启动于 07:04:53—07:05:25 UTC 完成，均退出 0。普通 ELF 为 `1b2b49e3456d0e5eb83c566fd2f6565ff451b5760bfb73ed0d6a191591319b1e`。普通构建前故意设置父环境 `MINIOS_ARCEOS_FEATURES=kernel-trap-audit`，正式入口明确覆盖为空，最终内核不含该控制标记及分配注入状态；审计 ELF 中对应注入状态确实存在。构建目录产生 18 个用户 ELF，其中 17 个实际嵌入普通内核，测试专用 fork-failure 不进入普通构建。

21 项宿主测试于 07:04:49—07:04:53 UTC 通过；迁移格式、项目格式、文档与两层 Git 差异检查于 07:09—07:10 UTC 通过，文档检查为 122 篇。审计运行后仅追加了父环境覆盖的宿主测试，编译源码和验收逻辑未变；最终清单明确记录该测试文件与审计时快照的差异。证据打包首次因 vendored 文件时间早于 ZIP 支持范围失败，`final-freeze.log` 保留原错误；调整归档时间戳兼容选项后 `final-freeze-2` 成功，未改变源码内容。

## 未验证与未迁移

- 未证明全局 OOM 可恢复：调度/等待队列、TLS、MemorySet 的其他使用者和其他底座模块仍有不可恢复分配路径。注入是指定任务、指定操作窗口，不等于物理内存耗尽后的全系统证明。
- `axmm` 部分页表可能保留到整个临时地址空间销毁，本轮证明失败装载事务的最终回收，不宣称在任意现存地址空间内逐表原地撤销。
- 未实现 exec、COW、按需堆、文件系统、fd/pipe/cwd、原 Shell、浮点、多核和内核栈 guard。新 fork 明确使用 eager copy。
- 未重跑旧 MiniOS 42 场景、旧镜像升级或远程 CI；没有学生试用或性能提升结论。

`mini-os-v04/build/fs.img` 初始不存在；`mini-os-learning/build/fs.img` 初始 SHA256 为 `05e3470688980223d43a202ef893a7c06d26005d7b212945b6825c11676d465d`。本轮 QEMU 不连接任何磁盘，结束核对见最终清单。没有重启 WSL、升级共享工具或操作其他项目。
