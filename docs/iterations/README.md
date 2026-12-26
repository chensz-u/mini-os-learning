# 迭代验证档案索引

[项目首页](../../README.md) · [文档总览](../README.md) · [验证记录](../verification.md)

本目录按日期保存项目演进过程中的设计落地、实测命令、边界回归与验收结论。日常阅读请优先从[架构与源码导航](../architecture.md)和[子系统设计文档](../README.md#2-子系统设计文档design)进入。

## 一、原教学内核 v0.5 演进与离线校验（2026-10）

| 日期 | 主题 | 记录 |
| --- | --- | --- |
| 2026-10-03 | 阻塞等待、fd 生命周期、进程审计、T17/T18 验收 | [blocking-wait](2026-10-03-blocking-wait.md) · [fd-lifecycle](2026-10-03-fd-lifecycle.md) · [process-lifecycle-audit](2026-10-03-process-lifecycle-audit.md) · [t17](2026-10-03-t17-acceptance.md) · [t18](2026-10-03-t18-stage-acceptance.md) |
| 2026-10-04 | COW 与按需堆、页帧回滚、内核地址空间、管道与 Shell、全量验收 | [cow-lazy-heap](2026-10-04-cow-lazy-heap.md) · [frame-rollback](2026-10-04-frame-rollback.md) · [kernel-address-space](2026-10-04-kernel-address-space.md) · [pipe-and-shell](2026-10-04-pipe-and-shell.md) · [pipe-shell-followup](2026-10-04-pipe-shell-followup.md) · [vm-boundary-fixes](2026-10-04-vm-boundary-fixes.md) · [full-acceptance](2026-10-04-full-acceptance.md) · [github-integration](2026-10-04-github-integration.md) |
| 2026-10-05 | 多级目录与 `cwd`、`unlink`/`statfs`、Shell 日志边界 | [directory-path-cwd](2026-10-05-directory-path-cwd.md) · [file-unlink-statfs](2026-10-05-file-unlink-statfs.md) · [shell-log-boundary](2026-10-05-shell-log-boundary.md) · [unlink-statfs-ci-closeout](2026-10-05-unlink-statfs-ci-closeout.md) |
| 2026-10-22 | 块缓存同步、目录 Shell 契约、离线镜像检查、文件 I/O 边界与运行溯源 | [cache-sync](2026-10-22-cache-sync.md) · [directory-shell-contract](2026-10-22-directory-shell-contract.md) · [fs-image-check](2026-10-22-fs-image-check.md) · [fs-io-boundary](2026-10-22-fs-io-boundary.md) · [run-provenance](2026-10-22-run-provenance.md) |
| 2026-10-23 | L19 块归属实验、启动 ELF 快照与发布核对 | [lab19-ownership](2026-10-23-lab19-ownership.md) · [launch-elf-snapshot](2026-10-23-launch-elf-snapshot.md) · [snapshot-lab-publication](2026-10-23-snapshot-lab-publication.md) |

## 二、ArceOS 迁移基础、用户态与进程（2026-11）

| 日期 | 主题 | 记录 |
| --- | --- | --- |
| 2026-11-09 | ArceOS v0.2.0 底座接入与平台边界 | [arceos-foundation](2026-11-09-arceos-foundation.md) |
| 2026-11-10 | 用户态陷入、COW、`exec` 提交边界与异常进程隔离 | [arceos-userspace](2026-11-10-arceos-userspace.md) · [arceos-cow](2026-11-10-arceos-cow.md) · [arceos-exec](2026-11-10-arceos-exec.md) · [arceos-failure-process](2026-11-10-arceos-failure-process.md) |

## 三、ArceOS 交互 Shell、按需堆与磁盘栈（2026-12-01）

| 日期 | 主题 | 记录 |
| --- | --- | --- |
| 2026-12-01 | 串口中断、按需堆、普通应用、I/O 生命周期、无盘与普通盘 Shell | [arceos-console-irq](2026-12-01-arceos-console-irq.md) · [arceos-lazy-heap](2026-12-01-arceos-lazy-heap.md) · [arceos-normal-apps](2026-12-01-arceos-normal-apps.md) · [arceos-io-lifecycle](2026-12-01-arceos-io-lifecycle.md) · [arceos-user-shell](2026-12-01-arceos-user-shell.md) · [arceos-disk-shell](2026-12-01-arceos-disk-shell.md) |

## 四、内存映射、日志恢复与并发同步（2026-12-12 至 12-16）

| 日期 | 主题 | 记录 |
| --- | --- | --- |
| 2026-12-12 | 匿名共享、启动与装载边界、设备错误、私有/共享映射、日志盘与写回 | [anonymous-sharing](2026-12-12-anonymous-sharing.md) · [arceos-boot](2026-12-12-arceos-boot.md) · [arceos-disk-io](2026-12-12-arceos-disk-io.md) · [private-mappings](2026-12-12-private-mappings.md) · [shared-mappings](2026-12-12-shared-mappings.md) · [storage-journal](2026-12-12-storage-journal.md) · [writeback](2026-12-12-writeback.md) |
| 2026-12-15 | 定向子进程等待、共享管道缓冲区、限时等待 | [directed-waits](2026-12-15-directed-waits.md) · [pipe-buffer](2026-12-15-pipe-buffer.md) · [word-deadlines](2026-12-15-word-deadlines.md) |
| 2026-12-16 | 常驻页帧索引与稀疏驻留拷贝 | [resident-frames](2026-12-16-resident-frames.md) |
