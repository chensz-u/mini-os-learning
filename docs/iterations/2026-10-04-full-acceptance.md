# 2026-10-04 累计生命周期与验收改动整体验收

本轮以当前累计源码运行一次完整验收，没有新增功能或修复代码。T01—T18及P01共19场景全部实际执行并通过，正常shell构建及独立镜像升级回归通过。无失败场景，无未执行的本轮必需门禁。此前日志单独归档，不用于补作本轮通过结果。

## 冻结基线

分支feat/v04，HEAD `dcaa45bae62611e40967f2fd9b78bd622b2ab71d`。开始时10项tracked修改、4份未跟踪迭代记录及2份未跟踪fd程序，全部保留。已读README、session_summary和最近四份迭代记录；未找到额外AGENTS.md。

证据目录`.local-evidence/acceptance-20261004/`包含221份tracked/非忽略未跟踪文件的完整source快照、逐文件SHA256、Git状态/HEAD/分支和binary diff。源码清单SHA256为`8e12845d843ebfc9cd2a5bf191c4ccfd6e204aeae8a264db272eafc4999339c7`，差异SHA256为`91c4462e20a7e6b0b2f424e3189105014c647c7d9a76539824cebf4ffc9ffd7b`。未跟踪源码也复制进source，不只保存无法涵盖它们的git diff。

运行前保存historical-results.json、historical-T11-persistence.json及整个historical-logs目录。本轮full-results.json和logs目录另存，后续upgrade不会覆盖它们。验收执行时间为北京时间2026-10-04上午，commands.json精确记录UTC起止时刻；日期来自本轮客户端日期，不改写前轮记录。

## 条件与实际门禁

专用WSL Ubuntu-C5-20.04/root，rustc1.85.0、QEMU4.2.1；未安装或升级工具。全部命令继承nice19、CPU0、CARGO_BUILD_JOBS=1，独立target `/root/.cache/minios-full-acceptance-20261004-target`。MINI_OS_ROUNDS/MINI_OS_FD_ROUNDS原本均未设置，仍在子进程环境显式清除，正式默认T14千轮、T18八轮；CASE=shell保证make test完整集合而不是单场景。实际环境保存configuration.json。

调用入口为`wsl -d Ubuntu-C5-20.04 -u root -- env PATH=/root/.cargo/bin:/usr/bin:/bin nice -n 19 taskset -c 0 python3 <worktree>/.local-evidence/full-acceptance.py`。脚本保留在忽略目录，逐命令执行、记录原始输出和退出码，遇非零停止而非吞错。

| 命令 | 本轮实际结果 | 原始输出及.exit |
| --- | --- | --- |
| rustc --version、qemu-system-riscv64 --version | 退出0，版本如上 | rust-version、qemu-version |
| make host-test | 退出0，54 Rust、21 Python（运行器13/fs更新3/构建5） | host-test |
| make fmt | 退出0，仅--check，未格式化源码 | fmt |
| make docs | 退出0，冻结基线22章/18实验/88文档/7 Mermaid | docs |
| make test CASE=shell | 退出0，19/19通过，实际1000/8轮 | full-test |
| make build CASE=shell | 退出0，正常shell构建 | shell-build |
| make upgrade-test | 退出0，独立旧镜像更新与数据保留回归 | upgrade-test |

表内文件位于证据目录，commands.json记录实际argv、起止时刻及退出码。运行中只使用运行器生成的test-T11/T12/T13/T15/T16/T18独立测试镜像和升级临时镜像，没有启动、创建或更新手动build/fs.img。

## 19场景结果与关联

cases.json实际包含19项，键集合精确为T01—T18加P01；本轮结果也为19项，同集合、无重复、全部passed。运行器开始会清空results.json，本轮检查日志mtime均晚于完整运行开始时刻；每项关联本轮原始日志、SHA256和修改时刻，见result-association.json。T11两次启动日志及本轮持久化摘要另外保留。完整日志为logs/T01.log至T18.log及P01.log。

T02是刻意kernel panic，属于预期通过；T05/T09的预定异常语义保留。T07要求目标持续运行，运行器达到3秒观测窗口后结束自己创建的QEMU；这也是预期通过，不把超时改为普遍成功。没有修改任何验收规则。

T14日志确认1000轮fork/exec/wait，Frame13、实际heap53568逐轮稳定；T17用当前强化事件链验收；T18日志确认8轮，各轮单任务、Frame14、实际heap75904恢复基线。数据只是当前ELF/受控场景结果，不作全系统无泄漏或生产安全声明。

## 正常shell与升级

正常shell文件应用清单为19项，不含fd_lifecycle、fd_exec_check；嵌入APPS仅shell，保存shell-apps.rs和shell-check.json。CASE=shell不触发os/build.rs中仅T16/T17启用的test_hooks配置；正常ELF的nm输出检查未发现test_hooks符号。依据构建条件和符号检查确认测试控制模块未编译进正常范围，本轮没有在手动盘启动shell或调用控制接口。

升级回归有必要：共享build.py增加磁盘场景、专用程序列表及fs-apps目录裁剪，离线升级工具使用同一应用目录，需核对T18专用程序不混入更新和原数据不受影响。upgrade-test采用独立临时v0.3源码、old-target和镜像，执行旧版写数据、新内核读旧盘、离线更新、新应用在旧内核fallback、新内核重启读回、空note检查。19正常应用更新、其它文件保留、只读重启摘要不变；新旧target不混用。logs/upgrade-*.log为本轮原始证据，未重复L18等无关历史实验。

## 完整性、边界与停止

final-integrity.json确认221份冻结文件哈希未变，主仓库手动镜像SHA256前后保持`05e3470688980223d43a202ef893a7c06d26005d7b212945b6825c11676d465d`；改进工作区运行前不存在build/fs.img，也未创建。收尾只新增本文和追加session_summary，旧修改和报告不动。

没有提交、推送、PR、发布、合并main、移动标签、重启WSL或改变其它项目/共享工具。本轮必需检查均执行；小时级压力、硬件、多核、任意OOM、设备错误恢复和学生试用仍未验证，未扩展这些矩阵。验收完成后停止，不继续添加功能。

交付记录新增后的文档检查另存delivery-docs.log/.exit；evidence-manifest.json保存本轮证据文件摘要，delivery-files.json保存最终报告和会话记录摘要。
