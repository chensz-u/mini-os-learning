# M2 系统调用与 trap 约定

这份表描述 M2 `lesson-13` / `v0.2.0` 的实际实现，来源为 [mini_abi](../../abi/src/lib.rs)、[用户 wrapper](../../user/src/lib.rs)、[trap handler](../../os/src/trap.rs) 和 [dispatch](../../os/src/syscall.rs)。后续版本扩展接口时应查对应版本源码。

## 请求与返回

用户在 U 态执行 `ecall`：a7 是调用号，a0 至 a2 是三个 `usize` 参数，返回值为 a0 的 `isize` 位模式。指针在 M2 中是用户 ELF 物理槽位内的整数地址。trap 保存寄存器，处理 U 态 ecall 后将 `sepc` 加 4；只有 YIELD、EXIT 主动轮转，其他调用继续当前任务。

| 名称 / 调用号 | a0、a1、a2 | 返回与行为 |
| --- | --- | --- |
| WRITE / 64 | fd、ptr、len | fd 只接受 1、2；成功输出全部字节并返回 len；非法 fd 返回 EBADF=-9；区间非法或整数溢出返回 EFAULT=-14 |
| EXIT / 93 | code、0、0 | code 记录为 i32，当前任务变为 Zombie 并调度；成功的用户任务不再续行 |
| YIELD / 124 | 0、0、0 | 返回 0，当前任务变为 Ready，环形选择下一 Ready 项 |
| GETPID / 172 | 0、0、0 | 返回当前槽位下标加 1；M2 内没有动态进程身份分配 |
| 未实现编号 | 按调用方传入 | ENOSYS=-38；当前任务继续 |

`abi` 中已经声明的 READ、FORK、EXEC、WAITPID、OPEN、CLOSE、SHUTDOWN 在 M2 的 dispatch 中没有实现，调用它们也返回 ENOSYS。常量存在不代表接口已交付。fd 1、2 都直接输出到 SBI，没有文件对象、输入或重定向。

## 指针检查与版本边界

`checked_user_range(ptr, len, base, base+0x40000)` 检查半开区间，先用 checked_add 拒绝加法绕回，再核对上下界。零长度在边界上合法；函数本身不读取内存。dispatch 通过检查后才逐字节读取，再通过 SBI 输出。T04 通过未知号、空地址和溢出区间验证拒绝分支。

应用表最多 8 项，每项物理槽位 `0x81000000 + i×0x40000`。ELF 被信任并来自仓库构建，M2 仅实现加载所需字段与段范围断言，不应把它用于任意外部不可信 ELF。M2 没有启用 Sv39 或跨页虚拟地址翻译，当前槽位检查也不是用户指令的硬件内存隔离。

## 上下文与内核栈

`Context` 按 C 布局包含 `x[32]`、status、pc，共 272 字节。汇编保存 31 个可变整数寄存器；x0 恒为零。status 偏移 256、pc 偏移 264；浮点寄存器不属于当前支持范围。

所有任务共用启动栈，成立条件是单核、进入 S 态后内核中断关闭、系统调用同步完成、没有挂起的内核调用帧。trap 把上下文复制到静态任务表，调度器返回下一个上下文地址，当前 Rust 调用栈退出后才恢复并返回用户。加入阻塞调用或内核抢占时必须复核这一设计。

用户异常码 0、1、2、3、4、5、6、7、12、13、15 被处理为当前任务 Zombie、exit=-11；内核 trap 则 panic。定时中断为 `(1<<63)|5`，只在 T07 初始化开启，每次按模拟机时基重新设定 10 ms 期限；中断续行不增加 PC。

上面的同步调用与栈条件描述 M2 历史快照。当前源码新增的 wait 在 syscall 边界登记延迟返回，仍不保存或恢复任务各自的内核调用栈；设计与旧章的区别见[阻塞等待](wait-blocking.md)。

## 复核命令

```sh
make test CASE=T03
make test CASE=T04
make test CASE=T05
make test CASE=T06
make test CASE=T07
```

T03—T06 要求 QEMU 正常退出。T07 要求 spin 持续运行、peer 完成、三次时钟事件并在 3 秒观察窗口后由 runner 终止；`RESULT T07 observed` 不表示任务已全部结束。完整规则在 [cases.json](../../tests/cases.json)。

## v0.4 的只读检查接口

前述表仍用于 M2 快照。当前新增 READDIR=1001（起始目录索引、FileInfo 写回指针、最多 64 项），TASKINFO=1002（起始任务槽、TaskInfo 指针、最多 8 项），MEMINFO=1003（MemoryInfo 写回指针、0、0）。前两项返回实际数量，MEMINFO 成功为 0；容量超限 EINVAL，整个输出范围不可写 EFAULT，无分页地址空间 ENOSYS。

TASKINFO 的起始值是物理槽，不是压紧后的任务行索引；Free 槽被跳过，因此不能简单用 `start += 返回数量` 分页。当前 `ps` 一次查询全部八个槽。接口没有返回下一槽游标，调用者应使用全量查询；未来另设计游标接口时需保持当前 ABI。

RISC-V64 的 FileInfo 是 32 字节名字及 usize 大小，共 40 字节；TaskInfo 是 PID、parent、state 及 32 字节名字，共 56 字节；MemoryInfo 是 total、used、frames、max_tasks，共 32 字节。实现逐字段写入初始化的字节数组，不复制结构体填充字节。定义以 [abi](../../abi/src/lib.rs) 和 [dispatch](../../os/src/syscall.rs) 为准，体验见 [v0.4 使用说明](../updates-v04.md)。

## 当前源码新增阻塞等待

`WAITPID_BLOCK=1004` 使用 a0=子 PID（`usize::MAX` 表示任意自己的子进程）、a1=i32 状态写回地址、a2=0。无匹配子进程返回 ECHILD；有子但调用者没有分页 Memory 返回 ENOSYS；状态范围不可写返回 EFAULT。匹配 Zombie 立即写回并回收；子仍活跃时登记 `Task.waiting`、转为 Waiting，用户暂不返回。

trap 已把 PC 前移四字节，Waiting 分支不把内核内部占位返回值 0 写入 a0。`next` 每次选择 Ready 前执行完成扫描；成功时先写退出码、再清子表项，最后把 PID 写入父保存的 a0，清等待条件并转 Ready。写回 EFAULT 时父收到错误，但 Zombie 仍在，供后续有效 wait 收取。详细时序见[阻塞等待设计](wait-blocking.md)。

`WAITPID=260` 的非阻塞 ABI 保持原样，子仍活跃返回 EAGAIN。新用户 wrapper 仅在 1004 返回 ENOSYS 时退回旧号加 yield 循环；旧应用和新内核仍按原来的 260 交互。TASKINFO 新增 `TASK_WAITING=4`，原来的 Ready=1、Running=2、Zombie=3 不变，三个检查结构仍分别为 40、56、32 字节。内部 `Task` 新增字段不属于用户结构体 ABI。

## 当前源码的 v0.5 fd、pipe 与 argv 扩展

当前 ABI 保留旧编号并新增 MiniOS 专用调用。RISC-V64 指针仍通过 `usize` 传递，负错误码以 `isize` 返回。`PIPE` 的用户输出布局是两个 `usize`，不是 POSIX `int[2]`；管道池耗尽返回 `ENFILE=-23`，任务 fd 槽耗尽返回 `EMFILE=-24`。

| 名称 / 调用号 | 参数 | 成功与错误 |
| --- | --- | --- |
| OPEN / 56 | name 指针、长度、flags | fd 从 3..15 分配；`OPEN_APPEND=2048` 使每次写追加到当时的 EOF |
| READ / 63、WRITE / 64 | fd、buffer 指针、长度 | 按 fd 对象分派；管道可能短读/短写或在系统调用边界挂起 |
| CLOSE / 57 | fd、0、0 | 关闭标准 fd 与普通 fd；已关闭或范围错误返回 EBADF=-9 |
| PIPE / 1006 | 两个 `usize` 输出区指针、0、0 | 成功 0；两个 fd 槽、用户可写缓冲区或固定 6 槽池不足时返回错误，失败不发布半个管道 |
| DUP2 / 1007 | oldfd、newfd、0 | 成功返回 newfd；先验证来源，来源无效时不覆盖目标；相等且有效为 no-op |
| EXECV / 1008 | NUL 终止字符串指针数组、参数数、0 | 字符串/参数越界报错误；成功替换用户上下文，入口 a0=argc、a1=argv；失败保留旧地址空间与 fd |

READ/WRITE 的上限检查先于其他验证，长度超过 65536 返回 `EINVAL`。READ 先验证用户地址范围再查 fd/方向，因此坏指针优先 `EFAULT`；其后无效 fd、错误方向优先于零长度成功。WRITE 先查 fd/方向和文件权限；文件与管道的有效零长度调用返回 0 而不访问缓冲区，控制台输出仍验证用户地址。两种调用中无效 fd 或错误方向的零长度请求仍返回 `EBADF`。这些优先级由 T12/T30 目标系统回归固定，不能随对象分派顺序变化。

任务初始 fd 0/1/2 分别引用 ConsoleIn、ConsoleOut、ConsoleErr；后续读写由表项对象类型决定，因此标准 fd 可被 `dup2` 重定向，也可被 `close` 关闭。fork 克隆 fd 表中的引用；exec 成功保留表；close、exit 和用户异常退出释放其拥有的引用。普通 open 始终从 fd 3 分配，这一点与 POSIX 在 0/1/2 空缺时使用最低 fd 的规则不同。

阻塞管道沿用共享内核栈的 syscall-boundary 状态机。READ/WRITE 被挂起时保存用户现场后的操作状态并让调度器运行其他任务；不恢复已离开的 Rust 调用栈。读者复制成功后才消费缓冲数据，写者先从自身地址空间快照将提交的数据；部分写返回正数，用户库 `write_all` 循环补齐。最后写端关闭且缓冲排空才返回 EOF，最后读端关闭后写返回 `EPIPE=-32`，不发送 SIGPIPE。终端暂时无输入仍按旧约定返回 0 并由 Shell yield 轮询，不等同于管道 EOF。

成功 `EXECV` 的 trap 返回路径必须保留新上下文中的 argc；若像普通 syscall 一样把 exec 的 0 写回 a0，程序入口会错误看到 `argc=0`。T32 参数回归和 T34 Shell argv 验收覆盖这一寄存器约定。T30—T34 的运行契约与资源证据见 [本轮记录](../iterations/2026-10-04-pipe-and-shell.md)；构建控制接口仅在相应测试场景启用。

## 当前源码的文件删除与空间快照

本节描述文件删除/statfs 开发版本，不改变上文 M2、v0.4 或 pipe/Shell 历史接口口径。定义见 [mini_abi](../../abi/src/lib.rs)，实现见 [dispatch](../../os/src/syscall.rs)与[文件对象](../../vfs/src/lib.rs)，目标系统证据见[开发记录](../iterations/2026-10-05-file-unlink-statfs.md)。旧内核未实现新编号时返回 `ENOSYS=-38`，常量存在不能代表旧版本支持。

| 名称 / 调用号 | a0、a1、a2 | 返回与错误 |
| --- | --- | --- |
| STATFS / 1009 | 用户输出指针、恰好 112 字节、版本 1 | 成功写入 FsInfo V1 并返回 0；长度或版本不符 EINVAL=-22，可写范围无效 EFAULT=-14，用户页准备失败 ENOMEM=-12，未挂载文件系统 ENOENT=-2，无分页用户地址空间 ENOSYS=-38 |
| UNLINK / 1010 | 名称字节指针、名称长度、保留值 0 | 成功删除名称并返回 0；非法长度/保留值/名称 EINVAL=-22，用户读取地址无效 EFAULT=-14，用户页准备失败 ENOMEM=-12，名称不存在或未挂载 ENOENT=-2，无分页用户地址空间 ENOSYS=-38 |

删除/statfs 初始实现采用平面名称。当前目录扩展保留调用号和返回约定，UNLINK 改为下节统一路径语义；不提供硬链接或 POSIX 权限模型。参数和完整路径复制检查在文件系统修改前完成；STATFS 先检查长度/版本，再验证并准备完整输出区。

`FsInfo` 使用 `repr(C)`，14 个顺序固定的 `u64` 字段，无指针，8 字节对齐，共 112 字节；内核显式按 little endian 编码，偏移如下。调用者传版本 1、长度 112，成功结果中 `version=1`、`struct_size=112`；不接受更大缓冲长度或未知版本，也不自动截断结构。后续扩展须明确新版本合同，不能静默改变 V1。

| 偏移（字节） | 字段 | 单位与含义 |
| --- | --- | --- |
| 0 | version | 版本号，当前 1 |
| 8 | struct_size | 字节，当前 112 |
| 16 | block_size | 每块字节数，当前 512 |
| 24 | data_blocks | 块，真实可分配数据区域容量；不含 superblock/inode 区等元数据区域 |
| 32 | free_data_blocks | 块，真实数据位图空闲数；数据区中的文件数据、索引及各层目录块均影响该值 |
| 40 | inodes | 个，inode 位图总容量，包括根 inode |
| 48 | free_inodes | 个，inode 位图空闲数 |
| 56 | visible_files | 个，根目录中仍有名称的普通文件，不含目录及下层文件 |
| 64 | logical_bytes | 字节，全树普通文件及已删除但仍打开文件的逻辑大小之和，每个 inode 对象只计一次；目录不计逻辑字节 |
| 72 | quota_bytes | 字节，逻辑总配额，当前 24 MiB |
| 80 | file_limit_bytes | 字节，单文件上限，当前 1 MiB |
| 88 | unlinked_files | 个，无名称但仍被打开描述持有的文件对象 |
| 96 | open_descriptions | 个，全系统普通文件的独立打开描述；分别 open 各计一次，fork/dup2 共享描述不重复计数 |
| 104 | open_file_fds | 个，所有任务指向普通文件的 fd 表项数；fork/dup2 的表项分别计数，不含控制台或管道 |

物理块空闲量和逻辑配额是不同指标：删除名称不会提前归还仍被句柄持有的物理块或 inode，也不会免除其逻辑配额。独立 open 通过 inode 身份关联同一文件对象；fork/dup2 保留共享打开描述和偏移，exec 保留 fd。UNLINK 后已有句柄继续按原权限读写；同名新建获得另一个 inode，与旧句柄内容隔离。最后一个打开描述和文件映射引用都释放后才回收旧文件的数据、所有索引块和 inode 位；close、dup2 覆盖、正常/异常退出及孤儿退出均通过引用所有权释放。根目录槽会复用，但保留目录高水位块，因此目录空间不保证退回创建前的值。

STATFS 是调用当时的全系统快照，不是某个 fd 的状态或用户内存统计；重复引用不能重复计算文件逻辑大小。`df > file` 时目标已创建或截断，快照包含该目标及其打开引用，但输出内容尚未写入。这一时序由普通 Shell 测试核对。

正常 SHUTDOWN 在现有权限检查后关闭所有任务 fd，触发最后引用回收，再同步磁盘缓存；同一镜像只读重启验证了名称消失、保留/同名新文件内容以及空间统计。已删除对象的存活状态只在内存登记，突然断电或强停可能留下无名称 inode；没有日志、fsck 或崩溃恢复保证。正常关闭持久性不能当作突然断电事务性的证据，旧 MiniOS 的物理设备错误仍受原驱动接口限制。

### ArceOS 磁盘入口的错误语义

- 只读设备允许查询、读取和执行程序。OPEN 请求写权限或需要新建文件时返回 `EROFS (-30)`，在已有文件上只读打开并附带 CREATE 不改变内容。MKDIR、RMDIR 和 UNLINK 在修改目录前检查只读状态。写只读 fd 仍返回 EBADF。
- 普通文件 READ 在设备错误时返回 `EIO (-5)`，本次调用不复制部分结果，也不推进共享偏移。读取程序失败时 exec 保留旧地址空间。
- WRITE 的写回失败也返回 EIO，本次共享偏移不推进。缓存中的内容、文件长度或名称可能已改变，重试追加操作前先核对内容。若最后一个未命名文件的回收写回失败，当前单卷实现把错误报告给下一次普通文件关闭或同步。CLOSE 返回 EIO 时该 fd 已经移除。
- 中途打断元数据更新可能留下不一致的磁盘状态。内核停用该挂载，后续磁盘访问及关闭同步返回 EIO。正常退出先写回缓存，再对协商支持 FLUSH 的设备发送刷新请求。详见[故障场景与验证](../iterations/2026-12-12-arceos-disk-io.md)。

## 当前源码的目录、路径和 cwd ABI

本节为目录开发版本的接口合同；完整运行结果见[本轮记录](../iterations/2026-10-05-directory-path-cwd.md)。结构以 [mini_abi](../../abi/src/lib.rs) 为准，旧调用号及 FileInfo、FsInfo、MemoryInfo、VmStat 布局均保留。没有分页用户地址空间时接口返回 ENOSYS；缺失 cwd/文件系统返回 ENOENT。

| 名称 / 调用号 | a0、a1、a2 | 成功返回 |
| --- | --- | --- |
| MKDIR / 1011 | 路径字节指针、字节数、0 | 创建一个空目录，0；不实现 `-p` |
| RMDIR / 1012 | 路径字节指针、字节数、0 | 删除一个空目录，0 |
| CHDIR / 1013 | 路径字节指针、字节数、0 | 原子替换调用进程 cwd，0；失败保留旧 cwd |
| GETCWD / 1014 | 输出指针、容量（字节）、0 | 规范绝对路径的字节数，不含 NUL，也不写 NUL |
| READDIRAT / 1015 | ReadDirRequest 指针、48、版本 1 | 实际写回条目数 |

路径不是 NUL 结尾字符串，长度是实际字节数，NUL 属于非法字符。保留参数非零返回 EINVAL=-22；路径长度 0 返回 EINVAL，超过 255 返回 ENAMETOOLONG=-36，长度检查先于路径指针读取。内核完整复制路径后检查 UTF-8 与组件，跨页合法输入受支持；无效用户范围 EFAULT=-14，页准备失败 ENOMEM=-12。绝对路径从根开始，相对路径从 cwd 开始。普通组件最多 27 字节，只接受 ASCII 字母数字与 `._-`；`.` 和 `..` 是特殊组件，连续 `/` 合并为分隔，根处 `..` 仍是根。根深度 0，目录最大深度 8，创建第 9 层返回 ENAMETOOLONG。组件、路径或深度超限均不截断。

逐组件访问真实目录，先检查当前对象是目录再处理后续组件。`missing/../file` 返回 ENOENT=-2；`file/../file`、`file/child` 和 `file/` 返回 ENOTDIR=-20。合法目录的尾随 `/` 被接受；OPEN、UNLINK 和 exec 对目录返回 EISDIR=-21，CHDIR、READDIRAT 和 RMDIR 对普通文件返回 ENOTDIR。OPEN_CREATE 不创建缺失的中间目录，也不将缺失且带尾随 `/` 的末级创建为普通文件。

MKDIR 对既有名称返回 EEXIST=-17；资源、物理空间或全树命名条目不足返回 ENOSPC=-28。修改操作先复制、验证完整输入，再改变目录项或引用。RMDIR 的 `/`（含全为 `/` 的写法）返回 EBUSY=-16；末级显式 `.`/`..` 返回 EINVAL。其余目标按路径解析、类型、非空、cwd 忙的顺序检查：非空返回 ENOTEMPTY=-39，优先于同时被活进程持有 cwd 的 EBUSY。内部父记录及空槽不算非空；空且无活进程 cwd 引用的目录删除后回收 inode、数据和索引块。没有独立打开目录 fd，OPEN 不能绕过这些删除条件。

fork 继承 cwd 的目录 inode 身份；父子之后分别 chdir，互不改变。成功 exec 保留 cwd，失败 exec 保留 cwd、fd 和原进程状态。正常/异常退出、孤儿退出和正常 shutdown 释放 cwd 引用。GETCWD 沿持久父关系重建名称；根返回 `/`，循环或不一致父关系返回 EIO=-5。容量不足返回 ERANGE=-34（优先于输出指针验证），零容量同样 ERANGE，输出不部分写入。容量充足时仅验证并写入实际路径长度的输出区，超出返回长度的缓冲区保持不变；跨页输出先准备全部待写页。

### READDIRAT V1 字节合同

请求与条目均为 `repr(C)`、8 字节对齐、48 字节，数值字段以 little endian 编码。请求不是内核引用用户结构体，而是先复制 48 字节再逐字段解码。

| 请求偏移 | u64 字段 | 含义 |
| --- | --- | --- |
| 0 | path_ptr | 路径字节指针 |
| 8 | path_len | 路径长度 |
| 16 | start | 从 0 开始的可见条目索引 |
| 24 | out_ptr | DirEntryInfo 数组写回指针 |
| 32 | capacity | 数组容量，0—64 |
| 40 | reserved | 必须是 0 |

| 条目偏移 | 字段 | 含义 |
| --- | --- | --- |
| 0 | name[32] | ASCII 名称，末尾零填充 |
| 32 | kind:u64 | 1 为普通文件，2 为目录 |
| 40 | size:u64 | 普通文件逻辑字节数，目录为 0 |

长度/版本错误、capacity>64 或 reserved 非零返回 EINVAL。完整请求及路径复制后，先验证并准备 `capacity×48` 字节的整个输出区，再解析目标目录并枚举；即使 start 已在末尾，非零容量的坏输出区仍返回 EFAULT。capacity=0 时输出长度为 0，接受 out_ptr=0，但仍检查请求、路径和目录类型；返回 0。零长度输出指针若超过用户地址上界仍为 EFAULT。正常成功仅写实际返回的条目，其余槽保持不变。

start 是可见名称顺序的索引，排除内部 `..`，不返回 `.`；start 达到或越过当前条目数返回 0。非零容量调用返回 0 表示枚举结束；零容量调用的 0 不证明目录为空。分页可令 start 加上刚返回的数量；不保证名称排序或跨调用快照。创建、删除与空槽复用可能改变后续页的索引，调用者若需要新的完整结果应从 0 重读。每次调用在当前单核系统调用内取得一致结果，最多 64 项。

旧 READDIR=1001 仍枚举根目录普通文件，与 cwd 无关，排除目录，使用 40 字节 FileInfo（name[32]、size:usize）。STATFS V1 仍为 112 字节：visible_files 仅根普通文件，logical_bytes 计全树普通文件和删除但仍打开对象，每个身份一次；目录数据/索引仅进入物理空间统计。全树命名条目上限 64（含普通文件、目录，不含根及内部父记录），单文件 1 MiB，总逻辑 24 MiB。

EXEC/EXECV 对含 `/` 的名字只按路径查找；裸名先 cwd，仅返回 ENOENT 时查根。目录、非法 ELF 或加载失败不回退；没有 PATH 环境变量搜索。Shell 和直接调用遵循同一规则。

## ArceOS 用户 Shell 的串口等待

`READ_WAIT=1016` 使用与 `READ=63` 相同的 `(fd, buf, len)`、长度限制和错误码。ArceOS Shell 内核在串口无输入时挂起调用任务，UART 收到数据后唤醒它。合法的零长度请求立即返回 0。普通文件和管道沿用各自的读取、EOF 和偏移语义。`dup2` 得到的输入描述符也可等待。

旧内核遇到该调用返回 `ENOSYS`。新 Shell 在该次响应后切换到原有 `READ` 与 `YIELD`，直到 Shell 进程退出。旧程序调用 `READ` 时，串口暂时无输入仍返回 0。

## ArceOS 内存映射与普通文件查询

迁移内核实现 `MMAP=222`、`MUNMAP=215`、`MPROTECT=226`、`MINCORE=232` 和 `MADVISE=233`。磁盘版还支持 `FSTAT=80` 和 `MSYNC=227`。文件映射持有独立于 fd 游标的文件引用。`MAP_SHARED=1` 按 inode 和文件页共享数据。`msync(addr, len, MS_SYNC=4)` 同步共享页并等待设备刷新，成功返回 0，区间内有未映射页返回 `ENOMEM`，含私有页或标志非法返回 `EINVAL`，写回或刷新失败返回 `EIO`。原教学内核未实现这组调用。参数、返回码和 `FileStat` 布局见[映射接口与运行示例](mmap.md)。
