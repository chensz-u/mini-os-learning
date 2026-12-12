# I/O 错误与 panic 边界审计

本文保留原教学内核的历史审计。ArceOS 版的后续工作见[磁盘错误处理](iterations/2026-12-12-arceos-disk-io.md)和[日志盘恢复](design/storage-journal.md)。

该审计依据当时的文件适配、[syscall](../os/src/syscall.rs)、[内存](../os/src/mm.rs)及 [easy-fs 块接口](../easy-fs/src/block_dev.rs)。它分类现有行为并说明后续改造成本，本次不改变设备驱动或文件系统错误接口，也不宣称设备错误已经恢复。

## 三类失败不能混为一谈

| 类型 | 当前具体位置 | 当前处理与边界 |
| --- | --- | --- |
| 内部不变量破坏 | 固定 PAGE Layout 的 unwrap、有效范围检查后的页查找/copy_out、固定磁盘块号/长度 assert | 依赖常量合法、页映射在单核同步操作期间不变；失败说明程序假设被破坏，需保留诊断，不能随意返回 0 |
| 可预期资源耗尽 | fork 表满、Frame/页表构建、用户读缓冲区与 ELF 缓冲区预留、fd 表满、文件/目录配额 | 已有路径分别返回 EAGAIN、ENOMEM、EMFILE、ENOSPC；返回错误不等于所有第三方分配都具备恢复机制 |
| 外部设备 I/O 失败 | `DeviceBlock::read_block/write_block` 的 VirtIO Result | 现有 `.expect("VirtIO block read/write")` 仍会 panic，错误没有传到用户态 |

`Name` 的 UTF-8/长度、已挂载 ROOT 的 expect、目录名字对应 inode 的 unwrap 也依赖各自内部条件。磁盘内容来自外部，若未经完整验证就用这些条件解释损坏映像，不能直接称为“内部不可能失败”。现有挂载布局检查与文件配额不等于通用磁盘损坏恢复。

easy-fs 缓存 16 项且无可替换项时会 `panic!("Run out of BlockCache!")`，缓存 Box/Arc 与部分目录分配也不是全部 fallible；这些属于资源边界而非用户地址错误。T16 注入的 Frame、临时缓冲区失败和 heap 基线检查，只覆盖受控的分配路径。T15 的固定种子文件操作模型检验内容、偏移和权限，也不制造 VirtIO 错误。

## 为什么不能删掉设备 expect 就算修复

easy-fs 的 `BlockDevice::read_block/write_block` 返回 `()`。简单吞掉 VirtIO 错误会让上层把失败读取当有效数据，或把失败写入当成功保存；用户仍可能收到成功字节数。当前 `.expect` 暴露故障并停止，虽不具备恢复能力，但改成伪成功会掩盖错误。

缓存 `sync` 先把 modified 清零，再执行设备写入，`Drop` 又调用 sync。若引入 Result，就须在写成功后清 dirty，失败后保留重试信息；析构函数不能把 Result 常规返回给调用者，因此需要显式、可失败的同步出口、关机失败策略和剩余 dirty cache 的处理规则。否则 syscall 返回 EIO 仍无法说明哪些写入真正持久化。

## 后续设备错误传播的实际成本

改造需从块接口向上贯通 Result：缓存建立/淘汰/sync、bitmap 分配释放、磁盘 inode 操作、VFS 创建/扩容/截断/读写，最终到 os 文件适配与 syscall。块缓存载入失败不能发布未初始化缓存；部分读取的返回字节数和文件 offset 也需明确定义。

bitmap 与 inode 扩容涉及多个块。中途失败可能已分配块却没挂入 inode，或元数据更新后数据写入失败；需要定义回滚、提交顺序与一致性保证。创建目录项、修改 inode 大小、截断释放块同样不能靠逐层 `?` 自动获得原子性。正常关机同步与突然断电恢复是不同需求；后者还涉及日志或其他事务设计。

验证应使用可按块号/次数失败的测试设备，分别检查读失败、数据写失败、元数据失败、sync/淘汰失败、错误后的再次访问与重新挂载。验收需同时观察 errno、offset、dirty 标记、bitmap/目录/inode 一致性及资源回收；没有这些证据前，只报告现有软件错误路径与正常关闭持久性，不报告硬件故障恢复或掉电一致性。
