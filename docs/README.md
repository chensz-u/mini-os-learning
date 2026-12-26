# MiniOS 文档总览

[项目首页](../README.md) · [架构与源码导航](architecture.md) · [中文教程索引](index.md) · [实验总表](../labs/README.md) · [ArceOS 迁移说明](../migration/arceos/README.md)

本目录按读者目标分为四层：入门教程、子系统设计、环境与操作手册、演示与迭代档案。

## 1. 教材与双内核入口

| 文档 | 说明 |
| --- | --- |
| [中文教程索引](index.md) | 00–21 章完整学习路线、对应里程碑标签与前置依赖 |
| [架构与源码导航](architecture.md) | 原教学内核与 ArceOS 版共享 crate 分层及关键执行路径 |
| [原内核命令手册](teaching-kernel.md) | 原教学内核构建、交互 Shell 命令、管道与重定向复现 |
| [ArceOS 迁移说明](../migration/arceos/README.md) | ArceOS v0.2.0 底座接入、COW/mmap/IPC/日志盘与完整验收 |
| [实验总表](../labs/README.md) | L01–L22 递进实验分组索引与独立 worktree 练习方法 |

## 2. 子系统设计文档（`design/`）

| 主题 | 文档 | 核心范围 |
| --- | --- | --- |
| 系统调用 | [syscalls.md](design/syscalls.md) | MiniOS ABI 编号、参数寄存器、错误码与跨版本兼容边界 |
| 内存与分页 | [memory.md](design/memory.md) | Sv39 三级页表、跨页参数校验与物理页帧生命周期 |
| 内核地址空间 | [kernel-address-space.md](design/kernel-address-space.md) | 恒等映射、设备 MMIO 与高/低地址边界 |
| COW 与按需堆 | [cow-lazy-heap.md](design/cow-lazy-heap.md) | 写时复制引用计数、`brk` 按页物化与失败回滚 |
| 内存映射 | [mmap.md](design/mmap.md) | 私有/共享映射、按需装页、`msync`/`fsync` 与匿名共享通信 |
| 进程生命周期 | [processes.md](design/processes.md) | 进程表、fork/exec/wait、孤儿收养与槽位回收 |
| 阻塞等待 | [wait-blocking.md](design/wait-blocking.md) | 阻塞 `waitpid` 状态机与定时唤醒边界 |
| 管道与 Shell | [pipe-and-shell.md](design/pipe-and-shell.md) | 1 KiB 环形缓冲区、标准描述符重定向与端点关闭语义 |
| 文件系统 | [files.md](design/files.md) | `mini-vfs` 与 `easy-fs` 层次、打开文件表与引用计数 |
| 多级目录 | [directory-path-cwd.md](design/directory-path-cwd.md) | 目录树解析、`cwd` 继承与路径边界 |
| 删除与容量查询 | [file-unlink-statfs.md](design/file-unlink-statfs.md) | 已打开文件延迟回收、`unlink` 与 `statfs` 配额 |
| 日志与断电恢复 | [storage-journal.md](design/storage-journal.md) | 2 MiB 重做日志格式、原子提交与崩溃重放协议 |
| 离线镜像校验 | [offline-image-check.md](design/offline-image-check.md) | `fs-pack` 块归属扫描、元数据一致性检查与镜像更新 |

## 3. 环境、使用与排障

| 文档 | 说明 |
| --- | --- |
| [快速开始](quickstart.md) | 首次构建与最小运行路径 |
| [环境说明](environment.md) | Linux/WSL2 工具链版本、固件摘要与隔离缓存说明 |
| [目录命令使用说明](directory-usage.md) | 多级目录与路径命令的操作示例与边界 |
| [v0.4 更新说明](updates-v04.md) | v0.4 引号解析、资源限额与 L16/L17 练习说明 |
| [I/O 错误审计](io-error-audit.md) | VirtIO 读写错误注入与只读挂载行为边界 |
| [故障排查](troubleshooting.md) | 工具链、QEMU、镜像锁与常见报错处理 |
| [试读方案](student-trial-plan.md) | 面向学习者的分阶段试读与反馈记录方案 |

## 4. 验证记录与开发档案

| 目录 / 文档 | 说明 |
| --- | --- |
| [验证记录](verification.md) | 各里程碑（M1–M3、v0.4–v0.5）的功能验收与远程 CI 摘要 |
| [阶段演示（`demos/`）](demos/m3-shell-and-files.md) | [M1 启动](demos/m1-boot.md) · [M2 任务](demos/m2-tasks.md) · [M3 Shell 与文件](demos/m3-shell-and-files.md) 及实测日志 |
| [迭代验证档案（`iterations/`）](iterations/README.md) | 47 份按日期归档的功能实现、压力测试与回归记录 |
| [迁移与演进计划（`plans/`）](plans/2026-11-09-arceos-migration.md) | 阻塞等待与 ArceOS 迁移阶段的技术拆解记录 |
