# 本地稳定性与阻塞 waitpid 改进记录（2026-10-03）

## 本轮范围和可信基线

本轮仅授权本地代码、测试和文档改进；不 push、PR、发布、修改可见性或远程内容。开始时主仓库 mini-os-learning/main 与已有 mini-os-v04/feat/v04 都为 `883c720cb22213ab9ecb4132cc6254671129a4b9`，Git 工作区干净，故复用后者。原发布 v0.4.1 源码仍是 `7d2449ef0be21d6e64c46cf11bca9b4d653394ce`，历史发布附件和原开发记录不代表本轮源码。本轮内核与目标测试固定基线提交为 `ba2795a6fc7d530c0dd1b60c818de92618eb3846`，尚未发布。

先读 README、session_summary 与源码定位：task.rs/trap.rs/trap.S/mm.rs/syscall.rs/fs.rs、用户 waitpid、构建/运行/升级脚本。源码确认旧 wait 重试、共享内核 trap 栈、Bare handler、粗粒度内核 RWX；旧完整验证属于历史执行证据。本轮先重跑 T10 六轮 smoke，随后运行新增定向与集成检查。源码没有被历史授权驱动进行远程操作。

保护主仓库手动 `build/fs.img`，开始 SHA256 为 `05e3470688980223d43a202ef893a7c06d26005d7b212945b6825c11676d465d`，本轮没有执行针对它的 fs-image/fs-update。所有文件操作、升级和只读设备实验使用独立测试镜像或临时镜像。没有重启/关闭 WSL、停止其他项目、升级共享工具、改 Rustlings 工具链或联系学生。

## 改动与取舍

| 文件组 | 改动与原因 |
| --- | --- |
| os/src/task.rs、trap.rs | 保存等待条件与 Waiting 状态；延迟完成、先写后清、唤醒；区分全部结束与 idle；Waiting 父也算存活 |
| abi/src/lib.rs、user/src/lib.rs、user/src/bin/ps.rs | 新增 WAITPID_BLOCK=1004 与 Waiting=4；旧 260 保留非阻塞；新封装遇 ENOSYS 才回退；ps 可显示 waiting |
| os/src/mm.rs、syscall.rs、test_hooks.rs、os/build.rs | T16/T17 编译专用一次性 Frame/缓冲区/写回失败及测试计时事件；正常构建不编译控制模块/1100分支 |
| user/src/bin/stability.rs、filemodel.rs、failpaths.rs、waitcheck.rs | 千轮生命周期、文件参考模型、失败恢复与机制验收，分别检查 Frame 和实际堆 |
| scripts/build.py、test.py、run.py、test_harness.py、tests/cases.json、windows.ps1 | 接入 T14—T17；新文件场景用 test-T15/test-T16 镜像；长测试轮数有界；拒绝把T15/T16从run/debug接到手动磁盘或缺盘启动 |
| scripts/test_upgrade.py | 增加新应用/旧内核的 wait 回退验证与用户数据摘要核对 |
| scripts/probe_io_error.py、Makefile | 提供独立只读设备写错复现；预期观察现有 kernel panic，明确未恢复 |
| labs/L18、scripts/check_lab18.py | 固定本地提交、删除两段实现的 starter、solution、真实 GREEN/RED/GREEN 与源码恢复 |
| 设计、教程演进、审计、试用方案、验证记录和 session_summary | 解释机制、保持历史标签、记录本轮证据及未执行事项 |

选择 syscall 边界状态机，没有挂起父的 Rust 内核调用栈。父保存用户 Context、目标子 PID 和四字节状态地址；PC 已跨过 ecall，进入 Waiting 后暂不恢复用户。子 exit 保留 Zombie，调度扫描通过父 Memory 写状态，成功后才清子槽，再把结果写入父 Context.a0 并改 Ready。失败返回 EFAULT 并保留子退出记录。单核且内核 SIE 关闭使检查/登记连续，没有另一个任务在其间 exit；该论证不能外推多核。

260 保持 EAGAIN 非阻塞行为，新 1004 才阻塞；新版 waitpid wrapper 在旧内核 ENOSYS 时回退。TaskInfo 仍 56 字节，原状态编号不变。旧镜像应用继续使用旧接口，新用户程序也验证了在旧内核上的 fallback。串口仍轮询，本轮没有改设备中断。

无 Ready 但有 Waiting 时留在 Bare idle，SIE=0、STIE 开启，WFI 后检查 STIP 并重新设 timer；伪唤醒不完成子等待。只有没有活跃/等待任务才关闭。正常子等待树仍有可运行叶子；T17 用编译专用计时事件把唯一任务停住，实测 idle 恢复，不把它称为普通 wait 的超时或串口等待。详细设计见[阻塞等待](../design/wait-blocking.md)。

## 实际命令、结果和日志

运行目录为 Windows 的 mini-os-v04，对应 WSL `/mnt/c/Users/陈盛漳/Desktop/操作系统训练营/mini-os-v04`。复用 Ubuntu-C5-20.04/root，命令环境如下；新旧版本没有共享 Cargo target：

```sh
export PATH=/root/.cargo/bin:/usr/bin:/bin
export CARGO_BUILD_JOBS=1
export CARGO_TARGET_DIR=/root/.cache/minios-v05-local-target
nice -n 19 taskset -c 0 make test CASE=T10
nice -n 19 taskset -c 0 env MINI_OS_ROUNDS=100 make test CASE=T14
nice -n 19 taskset -c 0 make test CASE=T14
nice -n 19 taskset -c 0 make test CASE=T15
nice -n 19 taskset -c 0 make test CASE=T16
nice -n 19 taskset -c 0 make test CASE=T17
nice -n 19 taskset -c 0 make host-test
nice -n 19 taskset -c 0 make fmt
nice -n 19 taskset -c 0 make test
nice -n 19 taskset -c 0 make upgrade-test
nice -n 19 taskset -c 0 python3 scripts/check_lab18.py
nice -n 19 taskset -c 0 make io-error-test
```

格式调整先执行同样范围的 cargo fmt，再 make fmt --check。本轮普通主机门禁为 54 Rust 测试与 12 Python 回归，另一个 ignored 子进程 fixture 由父测试调用，不重复计数。完整 QEMU 为 T01—T17 与 P01 共18场景，全部通过；T02 预期 panic，T07 保持 observed-live 超时观测规则。测试程序的 USER PANIC 永远判失败，不把关闭输出视为通过。

T14 首次新增场景曾因构建分支误把无磁盘测试当磁盘 exec 返回 ENOENT，已定位并修正场景分组；这不是内核资源泄漏。100 轮通过后扩大为同次启动1000轮。新阻塞 wrapper 集成后又跑千轮，最终父 Frame=13、实际 heap_used=53568 字节，每轮都断言相等，每100轮输出一次指标。检查退出23、子55改99父仍55、wait后无子与只剩父任务；没有用 Frame 回基线替代堆测量，也没有声称长期全系统无泄漏或性能提升。

T15 种子 `0x5eed1234`（1592594996），600次有界随机 open/read/write/close，配合确定性权限错误、独立偏移、13个fd耗尽/重用、完整字节读回和EOF。失败打印种子、步骤索引与全部操作记录，可以按相同种子和模型重放；并非任意随机磁盘损坏测试。

T16 先运行缺失控制接口时的 RED：1100返回 ENOSYS=-38，与预期0不同。加入仅测试构建的注入后，在 Frame 分配前倒计数0/4/8三个位置分别让 fork复制和exec装载返回 ENOMEM；临时页、实际堆恢复，原内存55和打开fd保持可用。读/写用户缓冲区失败先于I/O，fd偏移仍按a、b正确推进，随后真实fork/exec/wait成功。第一次严格堆比较发现lazy文件块缓存首次填充增加2304字节，定位为缓存预热，改为先读取exec_child后建立稳定基线；没有放宽误差或只检查Frame。

T17 先运行新1004缺失时RED：ENOSYS=-38，预期无子ECHILD=-10。实现后直接调用1004的父仅请求一次，parked期间peer能看到TASK_WAITING；子退出后resumed返回PID/状态。覆盖指定、多子、阻塞任意子、预退出、无子、活跃子坏指针、旧260 EAGAIN、迟写失败-14后同一Zombie51仍可收取。四代场景中parent10进入Waiting后父先退出，后代11退出71仍唤醒孤儿10；最后真实idle计时恢复。测试末父Frame=14、heap=57920字节，分别恢复初始基线，结束后零Frame。数字针对当前测试ELF，不是ABI常量。

upgrade-test使用真实本地v0.3 clone和单独临时old-target：旧版写入数据→新内核读旧磁盘→离线更新→新应用在旧内核fallback→新内核重启读取→空note，共6次目标系统启动；只读阶段摘要不变，UTF8/引号/history/自定义note与upgrade.txt保留。没有更新手动镜像。

L18固定源码ba2795a，临时本地clone与独立target中基线T17通过、starter在目标程序ENOSYS断言失败、solution通过，git diff为空。实验缺失等待登记和完成两个完整函数，idle作为脚手架需要解释，不要求顺带补驱动。试用方案已准备，未有实际学生参与，不能报告教学效果。

设备只读探针通过的含义是“正确复现现有致命失败”：在临时QEMU只读盘上writefile，观察 `KERNEL PANIC` 和 `VirtIO block write: IoError`，不是文件I/O恢复成功。easy-fs void BlockDevice、缓存sync/drop和多块元数据需要另行贯通错误设计，见[审计](../io-error-audit.md)。内部不变量unwrap、受控资源错误和外部I/O被分别分类，没有机械删除expect或吞错。

机器日志在 `tests/logs/T01.log`—`T17.log`、`P01.log`，最近完整集合为 `build/results.json`；升级 `tests/logs/upgrade-*.log`；实验 `tests/logs/L18-*.log`；设备 `tests/logs/io-readonly.log`。完整命令输出和预期失败原件在 `.local-evidence/v05-logs/`，包括 baseline-smoke、T14-100、stability-blocking-1000、T16-red、T17-red、host-test、full-test、upgrade-test、L18、io-error-test。这些目录是本地忽略产物，清理前须另存所需原始证据；本文记录的是实际运行结果。

## 未实施方向与下一轮排序

| 顺序 | 方向 | 收益、成本与依赖 |
| --- | --- | --- |
| 1 | 更多种子/故障点及长时压力 | 在已有模型上增强证据，成本较低；先保存种子和稳定缓存基线，避免过量重复编译 |
| 2 | 学生实际试用、更多独立实现任务 | 验证教材可用性，技术成本低但依赖学生参与；当前仅方案准备，不联系人员 |
| 3 | I/O错误贯通 | 让设备失败可诊断恢复，成本高；先设计可失败缓存与元数据部分提交，不能只删expect |
| 4 | 内核地址空间与细权限 | 保护内核代码/数据，成本高；须重做Bare/trap切换，细分用户页表内核RWX不足以保护Bare执行 |
| 5 | COW | 减少fork复制工作，成本中高；先测fork耗时、复制页数及峰值内存，再设计引用计数/写fault/回收 |
| 6 | unlink/seek | 扩展文件使用与配额回收，成本中等；先明确打开引用、删除后块归属及偏移语义 |
| 7 | 文件系统强停恢复 | 明确断电一致性，成本高；先独立盘观察强停损坏模式，再决定日志/事务，不在手动盘实验 |
| 8 | 多核、网络、GUI、完整POSIX | 偏离当前有界教学主线，依赖更多同步、驱动、ABI与测试；本轮不实现 |

尚未执行任意磁盘损坏/读错/元数据失败恢复、任意堆OOM恢复、小时级压力、性能基准和学生试用。串口轮询、粗粒度内核RWX/Bare、eager fork、单核8槽、无信号/取消/等待超时、PID长期溢出等限制仍存在。没有更改旧发布/lesson标签、原开发记录日期或主仓库源码，没有远程CI或新发布结果。

## 收尾核对

`make docs` 与 `make fmt` 均通过；22章、18实验、84份文档、7个Mermaid块的本地链接和旧标签检查有效。主仓库main仍883c720、Git干净，原手动磁盘收尾摘要与开始完全一致。普通shell最终构建通过，测试控制模块在该构建中没有编译。所有原发布/lesson标签保留。实现与教学文档在feat/v04留作本地提交，不合并main或远程发布。

收尾入口修复：审阅发现run.py只识别旧磁盘场景，新增T15/T16直接run会缺盘panic。宿主回归先记录两个case的SystemExit未出现（RED），再加启动前明确拒绝并提示make test，回归GREEN。最终host-test重跑为54Rust、12Python（运行器4、更新3、构建5）；内核与runner.boot未改变，已有18QEMU/升级/L18证据继续适用，没有为文档修改重复完整编译启动。日志 .local-evidence/v05-logs/file-entry-red.log 与host-test-final.log。
