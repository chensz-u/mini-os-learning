# ArceOS 磁盘错误、写回与挂载状态

2026-12-12，在 `mini-os-arceos-delivery` 的 `d0a98486a8659a61e0fb2ed99a679dc75852de39` 和已有本地启动改动上验证。保留原 easy-fs 的 32 MiB 布局、512 字节扇区和 16 项缓存，未改系统调用号。

## 在 Shell 中会看到什么

| 失败位置 | 对调用者的影响 | 可以继续做什么 |
| --- | --- | --- |
| 设备协商为只读 | 需要修改文件系统的操作返回 EROFS（-30） | 正常读取、执行程序和使用管道。旧程序可能显示 UNKNOWN |
| 读超级块、启动 ELF | 启动入口报告 mount 或 read 阶段 EIO（-5），没有用户进程 | 检查设备与镜像。完整读到的错误格式仍按原合同报告 EINVAL |
| 读普通文件、exec 读取程序 | 本次 read 不交付部分数据、不移动偏移。exec 不替换旧地址空间 | 可以重试读取。Shell 报告 exec 失败并收取状态 127 |
| 缓存修改已经完成，设备写回失败 | 调用返回 EIO，失败的缓存项保持脏状态。失败的 WRITE 不推进偏移，但修改可能已在缓存中生效 | 先检查内容。关机同步可以补写脏块，盲目重发追加请求可能重复写入 |
| 修改多块元数据时发生 I/O 错误 | 停用本次挂载并丢弃这台设备的不完整缓存。现有文件句柄和新装载请求收到 EIO | Shell 仍可响应 shutdown，日志报告挂载停用和同步失败。保留原盘，在副本上运行离线检查 |
| 设备 FLUSH 失败 | 普通命令可能已经成功，Shell 进程也可能已退出 0，最终仍报同步失败 | 不能从 QEMU 退出码推断持久化成功 |

## 实现和取舍

1. [本地驱动封装](../../migration/arceos/vendor/axdriver_virtio/UPSTREAM.md) 传出协商后的只读位，并把刷新交给 virtio-drivers 0.7.4。原封装的 flush 直接返回成功。仅在设备支持 FLUSH 时，底层才发送该请求。[磁盘适配](../../migration/arceos/src/disk.rs) 记录失败操作和扇区，错误返回到启动或系统调用边界。
2. [块缓存](../../easy-fs/src/block_cache.rs) 在整块读取成功后才发布缓存项。写回成功后才清脏标志。淘汰前同步仅有管理器持有的候选项，写失败保留原项。全局同步仍使用弱引用快照，等待缓存锁时不持有管理器锁。
3. [文件系统](../../easy-fs/src/efs.rs) 校验和解析同一份超级块。挂载完成目录检查后才替换根节点。[Inode](../../easy-fs/src/vfs.rs) 区分普通读错误、修改中断和修改完成后的写回错误。大文件回收可能在操作结束前淘汰脏块，遇到 I/O 错误时继续访问这些位图和索引有重复分配的风险，因此中断修改时停用该挂载。
4. [共享文件接口](../../os/src/fs.rs) 在确认目录可写后才发布写句柄。删除名称后先明确分离出的 inode 由谁持有，再发起写回。最后一个引用在 Drop 中触发的回收错误由下一次普通文件关闭或同步报告。这个通知按单卷合并，无法归因到每个 fd。
5. [磁盘验收](../../migration/arceos/disk_device.py) 只使用临时副本。按完整扇区内容定位测试数据，QEMU blkdebug 注入实际读写或刷新故障。串口检查把设备事件与命令结果、子任务、等待、Shell 退出和同步结论对应起来。普通启动不注入故障。

## 复现

在已配置两套固定工具链的仓库根目录运行以下命令。磁盘验收需要 QEMU 的 blkdebug 驱动。升级检查需要本地历史提交 `7d2449ef0be21d6e64c46cf11bca9b4d653394ce`。

```sh
make host-test
python3 -m unittest discover -s migration/arceos -p 'test_*.py'
python3 migration/arceos/disk_shell.py --check
python3 migration/arceos/disk_upgrade.py
python3 migration/arceos/io_audit.py
python3 migration/arceos/shell.py --check
```

设备验收中，一次性错误发生在追加数据的扇区。第一次写返回 EIO，关机重新同步后再启动，原内容 `sum=41` 和追加的 `sum=585987` 各出现一次。持续错误则要看到同一扇区在首次写和关闭同步时各失败一次。大文件删除只注入一次错误，随后拒绝 exec 和同步，证明停用状态不依赖持续的硬件故障。

## 证据与限制

原始记录位于本地 `.local-evidence/arceos-disk-io-2026-12-12/`。各批次的 `input.json`、`source.json`、`command.log` 和 `exit.json` 保存命令、源码哈希、输出和退出码。原本已有的改动与本轮工作一起包含在相对 HEAD 的差异中。

- `red/ro.log` 中旧内核运行 mkdir 后在设备写入处 panic。旧封装在刷新故障下仍输出正常关机。对照内核和旧应用来自前一轮启动验收，复现使用本轮新建的临时镜像。
- `data-read-red2` 和 `data-read-green` 覆盖超级块、文件、exec 及 Shell 程序第 8、31、166 个逻辑块（从零开始）。`write-red`、`write-green`、`write-large-red` 和 `write-large-green` 保留写回、删除和截断的对照日志。
- `cache-write-red` 与 `cache-write-green` 核对失败淘汰仍保留脏块，重新同步后只写成功一次。`write-host` 和 `abort-host` 核对偏移、末引用回收、挂载停用和空间计数。
- `disk-final` 记录了一次验收器假失败。关机时驱动在 Shell 退出和同步失败之间报告了具体扇区。新规则核对整个顺序，包含中间的设备事件。

适用范围是当前单核、单卷模型。停用挂载不能撤销错误发生前已经提交到介质的扇区。测试未覆盖断电恢复、任意磁盘损坏、多个并发挂载或所有堆分配失败。旧内核仍使用自己的 VirtIO 驱动，不能从 ArceOS 的设备注入结果推断旧驱动也能恢复。

## 本轮实测

所有目标测试使用独立镜像。WSL 中设置 `CARGO_BUILD_JOBS=1` 和离线构建，旧内核和迁移内核分开使用各自的 target。下表按验收对象列出结果，重复执行的轮次不累加。

| 验收对象 | 本轮结果 | 证据目录 |
| --- | --- | --- |
| 磁盘 Shell 的 `--check` | 17 次启动均符合预期。3 次普通启动、11 次设备专项、3 次异常镜像。故障用例要求指定错误和后续状态，QEMU 退出 0 本身不能判定通过 | `disk-integrity` |
| 真实交互入口 | `--read-only` 下 mkdir 返回 -30，此后 sum 3 4 得到 7，退出 0，镜像哈希保持不变。同一个临时工作区可正常 `--update`。缺少镜像时，两种入口都在编译前退出 2 | `cli-final`、`preflight-red`、`preflight-green` |
| 旧镜像升级 | v0.4.1 与迁移版共 5 次启动，拒绝覆盖同名用户文件 upper，更新 29 个应用并保留目录和用户数据。执行时尚未加上最终的驱动错误诊断行，ELF 单独记录 | `upgrade` |
| 进程和管道 | fd 继承与释放 8 轮、管道 100 轮、TTY 输入和 EOF 通过。内置 COW Shell 另跑 10 条命令，含 cowdemo、heapdemo、vmstat、无效程序和关机 | `io-audit`、`builtin-shell` |
| 共享代码对旧内核的影响 | `make test CASE=编号` 定向跑 T11、T15、T16、T18、T34、T36 至 T41，11 项、15 次启动全部通过。T15 对照 600 次文件操作，T37 与 T40 各完成 100 轮，结束时没有未关闭文件、未回收删除项或用户页 | `legacy-file-contracts`、`legacy-cases`、`legacy-unlink-stress`、`legacy-directory-stress` |
| 宿主检查 | `make host-test` 记录 104 项 Rust 通过、83 项 Python 通过。迁移目录另有 64 项 Python 通过，随后为磁盘专项接入离线检查，以新的真实启动结果为准 | `legacy-host`、`arceos-host-final` |
| 格式 | `make fmt`、easy-fs 和 ArceOS 的 cargo fmt 检查通过 | `fmt-legacy`、`fmt-easyfs`、`fmt-arceos` |

### 一次性写回失败后的磁盘

`disk-verified` 已验证重启读回，尚未保存这个副本的分配记录，故 `offline-before` 拒绝该证据。补上检查后，`disk-integrity` 在写入初始文件和失败后关机补写这两个时间点分别运行 `fs-pack <临时镜像> --check`。两次都是 33 个已分配 inode 和 3101 个数据及索引块。这次追加仍在原来的扇区内，无需新分配。离线检查前后镜像 SHA256 一致，随后的冷启动使用同一份镜像。持续故障和挂载停用场景没有这些恢复保证。

`offline-after` 在 QEMU 验收尚未结束时读取归档，因摘要还未生成而失败。归档完成后，`offline-bound` 对同一次运行的摘要校验通过。两个磁盘专项批次使用同一内核 ELF，SHA256 为 `0f3fd99760e444932132916c996a079cb20dec4d5f5febebfa8708dc709e56a1`。本地 `run-bindings.json` 关联各阶段的命令、退出码、源码差异、内核与串口日志，`bindings` 保存核对结果。升级采用的较早 ELF 为 `47f5a05095098af372fdcc15776205b1d2ba59676b5f9891ff8e85fb429e371a`。

本轮没有重跑旧内核全部场景，没有在远程 CI 或物理硬件上验证。
