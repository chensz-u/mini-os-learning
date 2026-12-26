# ArceOS 首个用户进程的启动边界

## 问题

基线 `d0a9848` 中，磁盘挂载和初始程序读取在主入口调用 `expect`，进程监督函数对 ELF 装载和任务准备调用 `unwrap`。用三份独立的 32 MiB 镜像启动生产磁盘内核，分别复现了三次 panic。ArceOS 的 panic 处理程序请求关机，QEMU 三次均返回 0。交互入口此前只检查 QEMU 退出码，容易误报成功。

## 职责划分

- [启动入口](../../migration/arceos/src/boot.rs) 选择内置目录或磁盘，读取初始程序。磁盘读取沿用进程 exec 的路径解析。ELF 段复制完成后在启动任务前释放读取缓冲区。
- [用户空间](../../migration/arceos/src/userspace.rs) 通过 `LoadedProgram::from_elf` 给初次启动和 exec 提供同一组装载结果。内存不足返回 ENOMEM，其余装载失败返回 EINVAL。exec 的参数布局仍由 [exec.rs](../../migration/arceos/src/exec.rs) 准备。
- [进程层](../../migration/arceos/src/process.rs) 接收地址空间和入口地址，成功准备任务后才发布槽位。任务准备失败返回给启动入口。教学探针仍对预期成功的任务使用断言。
- [交互入口](../../migration/arceos/shell_session.py) 即时转发串口输出，检查 QEMU 退出码和末行的 Shell 退出状态。启动错误、非零程序状态或缺少结束记录都会使宿主命令失败。

## 复现

运行 `python3 migration/arceos/disk_shell.py --check`。正常镜像经历三次启动，检查写入、重启、删除和资源回收。另三次启动使用单独的临时镜像，记录在 `build/arceos/disk-shell-result.json` 的 `rejections` 数组。

| 镜像 | 预期阶段 | 预期错误 |
| --- | --- | --- |
| 全零超级块 | mount | EINVAL (-22) |
| 合法文件系统，根目录无 shell | read | ENOENT (-2) |
| 文件只有 ELF 魔数和截断内容 | load | EINVAL (-22) |

每个失败场景必须输出唯一且匹配的错误，镜像哈希保持一致，串口不得出现 panic、任务启动或正常 Shell 结束记录。日志为 `build/arceos/disk-shell-reject-*.log`。本次处理范围限于启动层能收到的错误。easy-fs 底层扇区读写仍使用不可失败的块设备接口。

## 本轮验证

2026-12-12 在单核 RISC-V QEMU 上使用本地工作树和独立 Cargo target 验证。保留了原有的磁盘升级工作。原始证据放在本地 `.local-evidence/boot-boundary-2026-12-12/`，各批次的 `input.json`、`exit.json` 和 `source.json` 记录命令、退出码、源码及产物哈希。

| 入口或检查 | 实测结果 | 证据子目录 |
| --- | --- | --- |
| 改动前的三份异常镜像 | 三次 panic，QEMU 均退出 0，回归检查按预期失败 | red-build、red |
| `disk_shell.py --check` | 三次正常启动和三次拒绝启动均符合预期，三份异常镜像内容未变 | disk |
| `check.py --allocation-audit` | 默认 COW 通过，包含 25 个装载及任务准备分配失败点和 24 次 exec 回滚 | cow-alloc |
| `shell.py --check` | 10 条命令通过 | shell |
| `io_audit.main(['fd', 'tty'])` | 8 轮文件描述符回收，两个串口读者，合计接收 1,028 字节 | io |
| 交互入口接入真实 QEMU | 正常执行求和并退出 0，挂载失败时宿主进程退出 1 | interactive |
| 迁移宿主测试、Rust 格式、文档、git diff --check | 56 项测试通过，其他检查退出 0 | host |

文件描述符测试使用的初始 ELF 与 12 月 1 日的 io-warmed 归档 SHA256 相同。本轮每轮恢复到 926 页、346,090 字节堆用量。历史记录为 926 页、431,778 字节，差值 85,688 字节恰好等于这个 ELF 的大小。两次内核版本有其他差异，此处仅记录该工作负载的实测值。

未单独注入首次启动的任务创建失败与最终设备 flush 失败。原内核全量测试和远程 CI 沿用各自的历史记录。
