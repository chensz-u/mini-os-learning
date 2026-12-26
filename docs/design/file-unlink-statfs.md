# 文件删除与磁盘空间回收设计

## 1 概述

本轮以 MiniOS 单核、平面根目录、16 fd/8 任务和现有 easy-fs 镜像为基线，完成名称删除、打开后删除、最后引用回收和准确空间统计。依据为本轮用户要求、现有文件与进程源码；不增加目录树、硬链接或通用 VFS。statfs 表示文件系统快照，不等同内存统计。

## 2 功能与技术指标

UNLINK 删除名称但不提前销毁活句柄；同名新建与旧文件隔离。最后引用释放回收文件的数据、各级索引块和 inode 位。目标场景覆盖独立 open、dup2、fork、exec、exit、异常及正常 shutdown。正常文件限制仍为 1 MiB、逻辑总配额 24 MiB、可见名称最多 64；物理位图限制来自真实 superblock。镜像字段及目录项大小保持不变。

## 3 总体方案

磁盘 inode 的身份由挂载文件系统与 inode 编号决定，当前内核只挂载一个盘。easy-fs 暴露 inode 编号与 fallible create/write、detach/reclaim、位图统计。名称删除将目录项变为空槽；find/ls 跳过空槽，后续创建优先复用。根目录保持已分配的高水位槽空间，不收缩；其数据和索引块计入物理占用，稳定性基线在预热目录后建立。

内核用容量 128 的弱引用注册表统一同一 inode 的 `FileObject`。每个独立 OpenFile 强持有一个对象；fork/dup2 克隆外层打开描述的 Arc，沿用共享偏移并延长该对象寿命。注册表不持有强引用，不按名称登记，也不拿不同 Arc<Inode> 包装的计数推断全文件寿命。

## 4 模块及接口

公共调用号 `STATFS=1009`、`UNLINK=1010`。unlink 参数为名称指针、字节长度、保留零；有效长度 1..27，沿用 open 的 ASCII 平面名称规则，错误为 EINVAL/EFAULT/ENOENT。保留原 ABI。

`FsInfo` V1 为 repr(C) 的 14 个 u64 字段、112 字节，字段顺序：version、struct_size、block_size、data_blocks、free_data_blocks、inodes、free_inodes、visible_files、logical_bytes、quota_bytes、file_limit_bytes、unlinked_files、open_descriptions、open_file_fds。单位分别为版本/字节/块/个数；STATFS 参数为输出指针、恰好112的长度、版本1，长度/版本不符 EINVAL，地址无效 EFAULT，页准备失败 ENOMEM。所有字段显式编码为 little endian，不修改 MEMINFO/VMSTAT。

普通应用新增 rm、df；rm 多参数逐项执行，任何失败或输出错误最终非零。df 同时显示物理块与逻辑字节配额，写输出失败非零。df 重定向时报告的是输出写入前的快照，创建/截断目标已发生，其后写入量另行计入。

## 5 所有权与关键流程

open 按 inode 编号升级已有 Weak 或登记新对象；独立打开描述各持有同一对象。unlink 完成目录 detach 后将对象标记 unlinked；若没有活对象则立即 reclaim。已删除的对象最后 Drop 执行一次回收，期间 inode 位保持占用，禁止复用，因此旧 fd 不会转向新文件。expired Weak 在 close、exit、statfs/open 的维护点移除，释放元数据。

锁顺序为打开描述锁（如持有）→注册表→easy-fs锁→块缓存；对象 Drop 不获取注册表锁。注册表锁内不能释放最后强对象，不能再次进入 OpenFile 锁。单核 syscall 临界区不可抢占，名称检查、detach、状态设置之间不会丢失并发变化。

配额计算为可见文件逻辑字节加注册表中每个 unlinked inode 的逻辑字节，重复 open 只计算一次。append 在验证配额和分配后才推进 offset。读写 fd 权限不因 unlink 改变。成功 exec 保留 fd，失败 exec 保留旧上下文；close/dup2覆盖/exit/异常都通过同一 RAII 对象释放。

## 6 可靠性与失败语义

create 先保留 inode 和目录扩展资源；失败释放所有准备项，名称和目录不提交。文件增长先准备所有数据/索引块，任一分配失败撤销位图分配；成功后更新 inode 和内容。本轮文件 write 保持按一次调用全成或全败，不将失败提前推进 offset；管道短写合同不变。有效 bitmap 尾界由实际区域决定，不把存储容量尾位当可分配块。

内部布局不变量的断言保留；资源耗尽经 FsError 映射为 ENOSPC/ENOMEM。不宣称解决全局分配器 OOM 或设备 I/O 故障，原块设备接口不能传播错误。回收路径优先避免新堆分配；若实现需辅助空间，必须先准备再修改并记录限制。

## 7 持久化与兼容

正常 SHUTDOWN 显式清空所有任务 fd，再维护注册表并同步块缓存；不能只依赖当前进程退出。空目录项沿用现有零值表示，superblock、DiskInode、DirEntry 布局不变。packer/update 使用相同 fallible 操作并保留数据；旧镜像无需重格式化。已 unlink 但仍打开的 inode 状态只在内存登记，突然断电可能留下无名称 inode，暂无 fsck/日志恢复；正常关闭验证不能当作崩溃事务保证。

## 8 测试与实施计划

先宿主验证有效位图尾界、空/非空删除、直接/一级/二级索引释放、目录槽复用、inode耗尽、数据/索引和目录扩展 ENOSPC 回滚，再做内核生命周期。T36 验证基本及跨进程引用，T37 验证100轮空间/配额和用户缓冲区失败，T38以PID1测试程序验证shutdown仍持有删除文件与同镜像重启；独立普通CASE=shell入口验证rm/df/ls/cat、管道与重定向。仅测试构建可用窄 fd 身份/描述引用探针（1102）；正常构建无此符号或程序。必要已有 Frame 注入仅用于 T37。

验收器按阶段范围检查 inode 身份、描述/FD 引用变化、真实位图和逻辑用量、退出及资源恢复，负例覆盖提前/遗漏回收、同名混淆、独立 open 遗漏、孤儿配额与错序。目标输出使用有界整行写入，避免数字分段输出被异步诊断切碎；T38遵守 Shell 诊断静默边界。先定向再完整回归、升级、普通 Shell，最终保留普通构建。

## 9 环境与证据

复用已有 WSL/固定 Rust，单作业、nice19/CPU0、独立 current/历史 target；原手动 fs.img 不动。每次启动保留 ELF/日志/镜像摘要、源码、配置、时间、命令及退出码。证据在 `.local-evidence/file-unlink-statfs-2026-10-05/`，历史 CI 仅作基线。仅本地工作，不提交、推送、合并或发布。

## 10 符合性及边界

逐项执行上述生命周期、配额、物理位图及正常重启检查，实际结果写入本轮 iterations。目录高水位空间会保留，文件资源应精确归还；内存/Frame归还不能替代磁盘位图证据。硬链接、目录树、突然断电恢复、全局OOM与全部I/O故障不属于完成声明。
