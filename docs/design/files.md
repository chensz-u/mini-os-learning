# M3 块设备、文件和描述符设计

本页描述当前 v0.4 文件接口；原 M3 快照为 `v0.3.0`，v0.4 增加目录查询和保留数据的应用更新。源码入口为 [fs.rs](../../os/src/fs.rs)、[syscall.rs](../../os/src/syscall.rs)、[fs-pack](../../tools/fs-pack/src/main.rs)、[fs_image.py](../../scripts/fs_image.py)，上游复用范围见 [THIRD_PARTY](../../THIRD_PARTY.md)和 [easy-fs 接入记录](../../easy-fs/UPSTREAM.md)。

## 从宿主映像到文件

```mermaid
flowchart LR
    accTitle: 文件访问经过的层次
    accDescr: 用户 fd 经内核文件对象和 easy-fs 转成块请求，VirtIO 驱动访问 QEMU 暴露的宿主映像。
    user["用户 open/read/write"] --> fd["进程 fd 表"] --> file["OpenFile：inode 与 offset"]
    file --> easy["easy-fs 目录与内容块"] --> driver["轮询 VirtIO 块驱动"] --> qemu["QEMU 虚拟设备"] --> image["宿主专用 raw 映像"]
```

QEMU `virt` 暴露 legacy virtio-mmio，内核扫描八个槽查块设备。采用 `virtio-drivers 0.1.0`，Mutex 串行轮询；DMA 从恒等映射堆分配并按匹配 Layout 归还。每块 512 字节，固定 65536 块、32 MiB。只挂载打包器生成的专用布局，先检查超级块与根目录限额；不作为通用任意磁盘挂载器。

用户代码 ELF 在宿主构建，去调试段后进入 `build/fs-apps/`，打包器写入映像。shell 场景内核仅内嵌初始 shell，后续 exec 只从文件系统查 ELF；T10 等无磁盘测试保留对应内嵌应用集合。

## 映像规则

| 命令或场景 | 映像 | 行为 |
| --- | --- | --- |
| `make run` | `build/fs.img` | 不存在时创建，存在时保留 |
| `make fs-image` | `build/fs.img` | 显式创建，已有文件拒绝 |
| `python3 scripts/fs_image.py --apps build/fs-apps --force` | `build/fs.img` | 显式替换，原内容清空 |
| `make test CASE=T11` | `build/test-T11.img` | 测试开头准备一次，两次启动共用 |
| `make test CASE=T12` | `build/test-T12.img` | 独立测试映像，含坏 ELF 与数据夹具 |

普通构建不自动把新 ELF 写回已有映像。更新程序时须决定保留旧数据还是重建映像，不能默默格式化。测试生成的映像与手动体验的 fs.img 分开；只对这些项目文件操作，不连接宿主真实磁盘。

## 用户文件 ABI

open 的 flags 低两位：0 只读、1 只写、2 读写，3 无效；512 创建，1024 截断。截断要求可写，未知标志返回 EINVAL。名字长度 1—27 字节，允许 ASCII 字母数字与 `._-`，排除 `.`/`..`；没有路径分隔或子目录。

| 接口 | 成功 | 错误与边界 |
| --- | --- | --- |
| open | 返回 3—15 中空槽 fd | ENOENT、EINVAL、EMFILE；创建超根项限额 ENOSPC |
| read | 字节数，文件 EOF 为 0 | EBADF、EFAULT、ENOMEM；请求超过 64 KiB：EINVAL |
| write | 字节数 | EBADF、EFAULT、ENOMEM；文件及终端请求超过 64 KiB：EINVAL；增长越限额 ENOSPC |
| close | 0，并刷新块缓存 | fd=0—2、越界或已关闭：EBADF |

stdin=0 从 legacy SBI 取一个字节；无输入返回 0，由 shell yield 重试。stdout/stderr=1/2 逐块复制并输出；不是磁盘文件。用户参数方向分别用 Memory 的读/写权限检查；坏范围拒绝后不调用 inode 操作。

当前 main 的零长度 read 仍检查 fd 与可读权限：非法、已关闭、只写描述符返回 EBADF；合法 stdin/文件返回 0，不消费输入或移动 offset。请求大小上限和完整用户范围检查先执行。v0.4.0 标签存在零长度绕过 fd 的旧行为，v0.4.1 修复。

表中每项是 `Arc<Mutex<OpenFile>>`。父子 fork 继承同一个对象并共享 offset；新 open 独立建立 offset。close 只清本进程的一项，exit 清全部普通项；成功 exec 保留表。v0.4 提供只读 READDIR 查询；没有 seek、unlink、dup 或 close-on-exec。

## 容量与持久性

上游 easy-fs 的磁盘分配失败可能 unwrap，因此封装固定单文件 1 MiB、总逻辑数据 24 MiB、64 个目录项，先检查再增长。挂载已有映像时也检查这些限额。没有处理任意损坏元数据、坏块或所有异常磁盘条件。

close、exit、shutdown 调用 `block_cache_sync_all`。驱动 0.1.0 没有块 FLUSH API，QEMU 使用 `cache=writethrough`。T11 以正常 shutdown 后同映像重新挂载的内容为持久性证据，不保证突然断电、崩溃一致性或日志恢复。

## 验证入口

T11 两次正常启动读写 persistent.txt，并检查第二次只读后的映像摘要不变。T12 检查文件错误、创建/读取、文件执行、恶意 ELF 拒绝、用户 fault 后 shell 继续。宿主文件层测试用内存块设备覆盖模式、EOF、增长限额和继承 offset；其命令为 `cargo test --locked -p fs-pack -- --test-threads=1`，不能代替 VirtIO 的真实 QEMU 验证。

实际日志见 [M3 演示](../demos/m3-shell-and-files.md)。学习文件系统结构见 [rCore 第六章](https://rcore-os.cn/rCore-Tutorial-Book-v3/chapter6/index.html)，当前接口与限额以本页和源码为准。
