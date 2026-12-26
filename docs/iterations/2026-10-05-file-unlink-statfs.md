# 文件删除与磁盘空间回收开发记录（2026-10-05）

## 基线与边界

本轮起点分支feat/v04，HEAD `47aaa5afc63d80f4c1e86d426c294ab866f9f323`，工作区干净；与已合并main源码树一致。历史36场景CI只作为基线。本轮本地不提交、不推送、不合并、不发布；保留原始手动镜像。独立证据目录为`.local-evidence/file-unlink-statfs-2026-10-05/`；证据不包含在分发源码中。

## 设计与实现

见[设计](../design/file-unlink-statfs.md)。磁盘布局不变，目录空槽复用；打开对象按inode身份关联，Weak注册表不持有强引用。最后引用回收数据和所有索引块及inode。逻辑配额计入删除但仍打开的文件。STATFS V1为112字节，普通命令新增rm/df，正常关闭清空所有任务fd后同步。

## 开发失败与验证进展

冻结旧源码的真实QEMU RED：UNLINK及STATFS均返回ENOSYS -38，测试程序panic/exit101，QEMU本身退出0不能视为功能通过。宿主复现了跨设备同块号缓存错误，保存RED后将缓存键加入设备身份。首个宿主GREEN尝试发生同inode块嵌套锁死，终止该测试进程并移出嵌套初始化；无伪造退出码。十项底层测试和内核独立open/同名替换测试已通过。

T37第一轮600秒窗口在第90轮held阶段超时，已完成89轮精确恢复，没有观察到资源断言失败。根据该实际耗时改为1800秒，保留100轮及全部精确资源断言；第二轮实际运行1428秒、退出0。未通过增加堆误差、减少轮数或挑选日志规避失败。普通Shell第一次验收因同名cat命令分别出现在删除前后、校验器错误要求全局一次而失败；修复阶段定位，保留实际输出断言。严格task退出匹配也根据实际内联输出`alpha[task] cat exit=0`修正，仍核对完整内容与相应阶段退出。

独立审阅发现T36验收器未关联process-held的inode与引用/资源。先添加正式负例，RED退出1（应拒绝的伪造记录被接受），再关联阶段元数据、完成记录、独立描述/FD数及占用资源，GREEN十项测试通过，真实T36存档重验通过。这是验收漏洞修复，不是已复现内核生命周期缺陷。

完整默认集合第一次运行在T12失败：新增rm/df后的帮助文本与旧精确预期不一致。保存原始日志、ELF、结果和命令退出2后，仅更新这一完整帮助字符串；T12目标定向GREEN退出0。第二次完整集合另存`full-default-final`证据，不覆盖首次失败。

## 修改范围与取舍

- easy-fs的bitmap/layout/efs/vfs：真实有效位图统计，目录空槽复用，fallible inode及数据/索引准备和撤销，无分配回收遍历；block_cache加入设备身份，防止不同测试磁盘同块号交叉命中。磁盘格式未变。
- os/fs、syscall、task：以inode身份管理弱引用注册表；独立open分离偏移、fork/dup保留共享描述。unlink只摘名称，最后引用才释放块和inode；关闭、替换fd、退出/异常/孤儿和shutdown使用同一所有权路径。逻辑24MiB配额包含已删除但仍打开的对象。
- ABI/user：新增UNLINK1010和STATFS1009，V1固定112字节，正常rm/df及帮助；不改变已有调用号、等待、COW或管道短写合同。
- 构建/运行器/验收：接入T36/T37/T38独立磁盘并禁止run/debug误用手动镜像；正常应用26项，私有探针只用于测试。逐阶段身份、引用、内容、错误、退出、资源和恢复断言及负例，不以PASS数量代替。
- pack/update与来源记录：checked操作传播空间错误，保留数据升级；更新上游改动说明与GPL来源，不改原许可。

## 已执行目标证据

T36覆盖不存在/非法名称、坏指针、STATFS长度版本、空及非空删除、目录可见性、独立open、dup/fork、同名替换隔离、最后引用关闭、成功/失败exec、正常/异常退出、dup2替换、父先退出的孤儿与监督进程。父子协作通过有界128次状态查询确认Waiting，未使用固定延迟。故障子进程cause13及park/exit/resume按同一父子PID关联。rm多参数部分失败后继续，stdout/stderr关闭、df只读或关闭输出均以非零退出验证。

T37预热固定目录槽、缓存及最大索引后建立基线，100轮依次覆盖1字节、直接末端、第一个一级间接页、一级末端、第一个二级间接页和1MiB。每轮精确核对块/inode、逻辑用量、未链接对象、打开描述/fd、Frame、实际堆、任务槽，并核对累计最后回收计数。填满实际24MiB逻辑配额后，unlink且保留fd仍返回ENOSPC且偏移不动；最后close后同文件成功重试。READ及STATFS用户缓冲区Frame失败实际触发一次、窗口清除，返回ENOMEM；坏写指针EFAULT无文件副作用；同操作成功恢复。

定向T37最终资源：free_blocks61017、free_inodes4067、visible28、logical1753832、unlinked/opens/fds均0、frames34、heap159024、tasks1，和预热基线相等；任务结束后回到内核resident9。数值仅对应该程序/镜像构建，不硬编码为所有场景期望。Frame回归不是全部堆无泄漏证明，实际堆另行精确比较；不能推导任意轮数或全局OOM。

T38以正常权限的PID1入口持有已删除ghost后shutdown，全任务关闭fd并同步。同一镜像同一ELF第二次启动选择只读验证：ghost无名称、保留文件及同名新内容正确、块/inode/逻辑快照相等，无活跃对象；只读重启镜像SHA不变。没有绕过shutdown权限，也没有宣称强停恢复。

独立正常CASE=shell实际执行df、写/读、ls、rm混合成功失败、删除后cat的ENOENT、df管道到wc及cat、df重定向后cat、rm输出文件及最终df。以命令阶段、不同子PID、真实任务退出及Shell阶段退出、精确内容/errno和前后statfs关联验收。重定向的df快照包括其已经open的输出文件及fd，但不包括尚未写出的内容。

## 最终验证状态

已运行`make host-test fmt docs`退出0：70项Rust通过、1项ignore（由其他升级测试调用的subprocess fixture helper），54项Python通过；格式及102份文档/22课/18实验/9个Mermaid检查通过。十项unlink验收正式测试含多变体负例。

第二次`make test`于2026-10-05 08:54:43—09:32:27 UTC（北京时间16:54:43—17:32:27）退出0，39个唯一场景T01—T38及P01全部通过，共42次目标启动，T11/T34/T38各两次。T02预期panic、T07持续运行观测超时保留。T14实际1000轮、T18实际8轮、T37实际100轮；T16/T19为eager，其他当前场景为COW。T37完整集合末尾精确恢复数值与上述定向基线相等，失败窗口实际触发后清除并成功恢复。

`make upgrade-test`退出0，因checked pack/update及普通应用清单改变而执行；6次真实启动验证v0.3原数据、新程序更新、旧内核运行新版lifecycle、引号/历史、只读重启和空文件。旧源码独立target。旧v0.3实际fork为eager，运行器通用默认模式标签不能作为旧内核模式证据；当前内核均由正常COW构建验证。

`python3 scripts/test_file_shell.py`及`python3 scripts/test_memory_shell.py`分别退出0：普通Shell13阶段文件命令、管道/重定向/错误行为通过；cowdemo、heapdemo、vmstat三个不同子任务，实际任务及阶段退出0、资源/默认COW指标通过。最后保留普通COW Shell及精确26个普通应用，正常内核没有私有控制/回收统计符号。没有为了增加证据重跑性能对比矩阵，未改变内存算法。

本轮运行源码指纹`5cae4f676f96fe54dd247a70cca180db570d61150764b4f6b8ad2c8d9a02ce37`，HEAD保持基线；最终源码完整清单和ZIP另记各文件原始SHA。手动优化镜像始终不存在；主仓库镜像仍为SHA256 `05e3470688980223d43a202ef893a7c06d26005d7b212945b6825c11676d465d`。未列入本轮差异的基线文件逐个原始字节比较无变化。最终记录和session完成后再次检查文档、diff及证据关联。

## 命令与复现入口

最终普通Shell ELF SHA256为`eb233e8777ae1b69a4ad40ee9855347b8d6f10172c6f61850f3523b6d6f35ef0`，两个普通Shell启动使用相同内核；应用逐项哈希和启动关联由`final-integrity.json`记录。T38只读前后镜像SHA均为`b70ea26594ae696148a4fc84f816e16842d1a5cf9165614ce85ee9f1b9a165df`。完整集合T37实际目标启动09:09:38—09:32:00 UTC，约1342秒，不将该环境耗时称为性能提升。

复用Ubuntu-C5-20.04、Rust1.85、QEMU4.2.1；nice19、taskset CPU0、jobs1，current与baseline/升级旧源码独立Cargo target。运行环境清除意外MINI_OS_ROUNDS/FD_ROUNDS及fork覆盖；正式T14=1000、T18=8、T37=100。命令通过本轮证据目录`run.py`记录UTC时间、cwd、argv、环境、原始输出及退出码。完整集合入口`make test`，定向`python3 scripts/test.py T36/T37/T38`；正常`python3 scripts/test_file_shell.py`和`python3 scripts/test_memory_shell.py`；升级`make upgrade-test`。证据包括失败尝试，不随交付源码公开。

最终`commands.json`、`final-integrity.json`、`delivery-source-manifest.json`与源码ZIP/二进制diff用于逐次关联；`full-logs/`保留本轮真实启动日志、run元数据及对应ELF。强制检查源码指纹、每场景实际fork模式、时间范围、日志/ELF摘要，避免使用旧结果补齐。

## 限制

最终文档和`git diff --check`退出0，交付关联脚本核对39个唯一场景/42次启动、6次升级启动、两个普通Shell内核及应用、所有源码原始哈希、手动磁盘和未修改基线文件通过。归档脚本首次误以为T11存在总run.json而FileNotFound退出1；T11本来仅提供两个独立boot元数据，均已严格验证。修正归档选择后退出0，保留首次失败；未放宽目标验收。最终再冻结完成文档并重验关联，scope到此结束。

根目录保留高水位块，预热后比较稳定基线。仍无突然断电恢复/fsck、通用分配器OOM或设备I/O错误传播；原块设备接口失败可panic。仅单hart内核不可抢占临界区语义，不宣称POSIX、多核或崩溃事务保证。
