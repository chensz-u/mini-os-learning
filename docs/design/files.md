# M3 块设备、文件和描述符设计

本页保留 v0.4 文件接口的历史描述，当前目录、删除/统计与统一fd演进见[目录设计](directory-path-cwd.md)、[删除与统计设计](file-unlink-statfs.md)和[管道设计](pipe-and-shell.md)。以下历史章节描述 v0.4 文件接口；原 M3 快照为 `v0.3.0`，v0.4 增加目录查询和保留数据的应用更新。源码入口为 [现有共享文件实现](../../vfs/src/lib.rs)、[原内核适配](../../os/src/fs.rs)、[syscall.rs](../../os/src/syscall.rs)、[fs-pack](../../tools/fs-pack/src/main.rs)、[fs_image.py](../../scripts/fs_image.py)，上游复用范围见 [THIRD_PARTY](../../THIRD_PARTY.md)和 [easy-fs 接入记录](../../easy-fs/UPSTREAM.md)。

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

## 当前删除与回收演进

当前源码新增STATFS/UNLINK和普通rm/df；分配耗尽经checked操作返回ENOSPC，预先准备所需全部块再提交文件增长。目录空槽复用，最后打开对象释放时回收数据、间接索引和inode。注册表按inode身份共享文件对象，而独立open仍有独立offset；删除但仍打开的文件继续占用逻辑配额与真实位图。正常shutdown先清空所有任务fd再同步，突然断电恢复仍未实现。详见[当前设计](file-unlink-statfs.md)。历史v0.4中的“没有unlink/dup”与资源unwrap描述不代表当前源码。

## 当前目录树与 cwd 演进

目录开发版本保持 superblock、DiskInode 和 DirEntry 的磁盘布局；新非根目录保存内部 `..` 父 inode 条目，不保存 `.`，根 inode 0 的父为自身。父关系持久保存在磁盘，cwd 持有实际目录 inode 引用；不以路径字符串或临时 Arc 引用计数判断对象身份或删除繁忙。fork 继承 cwd，exec 保留，chdir 仅替换调用任务的引用，退出和正常 shutdown 释放。

统一解析绝对/相对路径，逐个访问目录组件。路径最多 255 字节，名称最多 27 字节，目录深度最多 8 层；`missing/../file` 不跳过缺失组件，`file/../file` 不跳过普通文件类型错误。文件打开、删除、程序查找和重定向沿用同一规则。OPEN 仍返回普通文件 fd，目录目标 EISDIR；目录通过 MKDIR/RMDIR/CHDIR/GETCWD/READDIRAT 操作，具体编号、48 字节枚举布局与错误优先级见[ABI](syscalls.md)。

mkdir 先准备 inode、父记录块及父目录增长资源，准备失败回滚后才返回，成功时发布名称。rmdir 按类型、非空、cwd 忙检查，非空优先 ENOTEMPTY，空目录仍被活任务 cwd 持有时 EBUSY；根和显式点组件不允许删除。删除回收该目录全部数据/索引及 inode；父目录空槽复用，父目录自身高水位块可能保留，不能以父目录必须缩小作为回收合同。普通文件 unlink 的删除后旧 fd 生存、同名新建身份隔离和最后打开描述释放后回收合同保持。

全树最多 64 个命名条目，文件与目录一起计数，根和内部父记录不计。普通文件单个 1 MiB，全树逻辑总额 24 MiB；子目录文件及删除但仍打开文件按身份计一次。目录内容和索引只占真实物理块，不计普通文件逻辑字节。STATFS V1 不扩布局：visible_files 仍为根目录普通文件数，logical_bytes 为全树普通文件及删除打开对象总额。旧 READDIR/FileInfo 仍列根普通文件；READDIRAT 列指定目录的文件和目录，排除内部父项。

新内核直接使用旧平面镜像，旧根目录不需要补写父记录或重格式化；旧内核使用新目录树镜像不受支持。离线 pack/update 校验有界目录树与全树限额，程序更新保留用户子树及内容。若根目录存在与程序同名的目录，更新拒绝；更新通过临时镜像准备后原子替换，拒绝或失败时原镜像不变。普通构建仍不自动更新已有手动磁盘。

正常关闭先释放任务 fd/cwd 引用，再同步缓存；重启后的目录类型、父关系、内容和空间由专用镜像验证，不代表突然断电恢复。当前实施与运行结果分别见[本轮记录](../iterations/2026-10-05-directory-path-cwd.md)，操作示例见[目录使用说明](../directory-usage.md)。
