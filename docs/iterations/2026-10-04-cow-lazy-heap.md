# 2026-10-04 v0.5 COW 与按需堆功能交付

本轮在 mini-os-v04 的 feat/v04、HEAD dcaa45bae62611e40967f2fd9b78bd622b2ab71d 上完成本地内存升级。普通 fork 默认 COW，正常 Shell 可以运行 cowdemo、heapdemo、vmstat；主仓库磁盘未更新，本轮演示使用 build/test-memory-shell.img。没有提交、推送、发布、合并或移动标签。

## 基线与边界

初始230文件快照与上一轮 delivery-source-manifest.json 逐项相同，差异基线 SHA256 5ca18344d7ba178b366c00444989c6cce7cd3b36c739dbd8ead2d1bd9dd8a94e。保留之前全部源码和记录，包括 waitcheck、T17/T18验收、T19探针。原始 build/results.json 和 tests/logs 已归档为 historical-*，不充当本轮通过结果。

专用 Ubuntu-C5-20.04/root，nice19、CPU0、CARGO_BUILD_JOBS=1。当前 target=/root/.cache/minios-cow-lazy-heap-2026-10-04-target；对比另用其 -cow/-eager 两个 target，旧版本 upgrade 源码用独立临时 old-target。清除 MINI_OS_ROUNDS/FD_ROUNDS/FRAME_LIMIT/FRAME_REPEATS 后正式验收；实测分别1000、8、limit=0/repeats=2。未安装或升级工具、重启WSL、停止其他任务。

## 机制与修改

- os/src/mm.rs：用户页改为 SharedFrame。物理 Frame 与独立的引用元数据分配都可以返回失败；clone 只增加单核引用数，最后所有者 Drop 才释放物理页。页表仍独占。全局物理数据页不随共享引用数重复计数。
- os/src/mm/access.rs：逻辑权限保留，COW以PTE软件位及元数据标记暂时撤销W。子页表全部构建成功才改父PTE；文件引用复制提前完成，任务发布阶段无分配。用户写故障共享页复制、独占页恢复W，sfence后重试原指令；真正只读页不会升级。
- 统一prepare完整验证范围，暂存全部新数据页和元数据，再构建缺失中间页表并记录撤销项；最后才复制和提交叶PTE。第二数据页失败没有提交第一页，临时资源释放。失败 errno 保留 EFAULT/ENOMEM，用户缺页 ENOMEM 仅结束当前任务为-12；非法访问为-11。
- syscall.rs、task.rs、trap.rs：READ文件/终端在消费数据前准备目的页；wait在写回成功后才收取Zombie。TASKINFO、MEMINFO、VMSTAT、READDIR、WRITE、exec字符串均通过统一访问路径。保留内部Some不变量的unwrap，不再对可失败copyout直接unwrap。
- brk扩大只记录范围，首次用户load/store或内核读写清零物化，页不可执行。heap_base取最高ELF装载结束地址对齐，heap_limit=0x7fb000，保留栈前一页间隔。收缩释放完整页及共享引用，部分页保留；内核按字节break检查，硬件不保证已映射部分页内每字节越界故障。空页表/Vec容量可保留到地址空间销毁。
- fork继承未物化预约及已物化COW；父子break独立。成功exec换新堆并释放旧引用，进程计数归零；失败exec保留旧堆、内容及fd。exit释放当前空间。
- abi与用户库：旧MEMINFO保持4个usize/32字节。BRK=214查询0/成功返回新break，sbrk成功返回旧break；这是MiniOS语义。VMSTAT=1005要求size=184/version=1，23个usize；当前物理/数据/页表、进程驻留/堆/共享/COW、全局累计事件、当前进程事件、成功fork提交快照。统计缓冲区先准备后采样。fork子进程计数从0开始，exec重置；累计计数不是资源泄漏判据。
- 三个普通程序、vm_support有界状态协作；T20功能、T21失败、T22组合、T23测量及vm_exec_check为私有测试。构建、内核场景、磁盘测试、Windows CASE及run/debug保护均接入；正常22程序清单排除私有程序。frame_audit仅T19/T21，18是当前任务下一内存syscall窗口、19是下一用户缺页窗口；结束必清窗。

## 本轮执行与原始证据

证据根目录：.local-evidence/cow-lazy-heap-2026-10-04/。commands.json保存实际argv、UTC起止、环境及退出码；每条命令有同名.log/.exit以及执行前-source.json/-diff.patch。通用启动前缀为 `wsl -d Ubuntu-C5-20.04 -u root -- env PATH=/root/.cargo/bin:/usr/bin:/bin nice -n 19 taskset -c 0 python3 .local-evidence/cow-command.py <记录名> <命令>`。

|命令/记录|结果与用途|
|---|---|
|qemu-A-red / make test CASE=T20|退出2，测试代码static mut需要unsafe，修正测试编译问题|
|qemu-A-red-runtime / make test CASE=T20|退出2，旧内核VMSTAT=-38，期望的新功能RED|
|qemu-A-first、A-confirm / make test CASE=T20|退出0，初始COW用户写/重复一复制/独占恢复|
|qemu-B-first、qemu-feature-final / make test CASE=T20|退出0，堆、普通程序、跨页访问、exec、只读/guard、多子及父先退出|
|qemu-C-failure-first、extended / make test CASE=T21|退出0，第二页分配失败、表分配失败、wait Zombie保留、fork全点及缺页OOM|
|qemu-C-combo-first / make test CASE=T22|退出0，预热后8轮组合Frame/实际堆精确恢复|
|qemu-C-benchmark-smoke|退出2，目标正确但验收先于CRLF规范化；保留原日志，修正Python规范化位置|
|qemu-C-benchmark-green|退出0，同一目标日志格式正确验收；未放宽断言|
|host-gates / make host-test fmt docs|退出0，54 Rust、26 Python，格式及文档检查|
|full-suite-v05 / make test|退出0，完整24项T01—T23/P01；T02预期panic、T07持续观测语义保持|
|qemu-comparison / python3 scripts/compare_fork.py --out .local-evidence/cow-lazy-heap-2026-10-04/comparison|退出0，12独立启动，逐对用户ELF哈希相同|
|qemu-upgrade-v05 / make upgrade-test|退出0，六会话独立旧镜像，22程序更新，用户数据/只读重启摘要保持；共享构建及程序列表变化相关|
|qemu-normal-shell / python3 scripts/test_memory_shell.py|退出0，普通shell独立磁盘实际执行三程序，三个shell子退出均0|

完整回归日志在 full-suite-v05/，结果/日志摘要关联在 result-association.json；更早阶段日志对应各自-source.json，不能混为最终源码结果。T14千轮Frame13/实际堆53696保持；T18、T19及T22稳定Frame14/堆76048（运行日志各自含基线）。T19本轮重新测得小fork/exec17、大19，并完成144注入、8成功边界和152恢复；T16/T19显式eager保留旧矩阵目的，其余默认cow。

## 新功能目标证据

T20实际检查双向COW隔离、同页重复写只复制一次、唯一所有者不复制；3个共享子进程退出50/51/52，父保留91；父退出48后后代仍读91/写93并退出49。堆预约不增加数据页，首次读零、首次写物化、未物化fork、父子独立break、跨页read为abcdef/copyin零、内核TASKINFO/READDIR/MEMINFO隔离、成功exec退出73且新堆/计数为0、失败exec保留旧堆；收缩再增长零、越界/溢出及guard/只读异常都通过。

T21跨两页lazy/COW READ均point=1、attempts=2、真实FIRED=1；Frame、实际堆、驻留/共享状态精确恢复，成功重试abcdef证明未推进共享文件偏移。跨2MiB分界table point=2/attempts=3失败精确恢复，再成功读；这是分配新表前的失败，不声称已注入每种中间表撤销路径。wait跨页point=1失败保留Zombie，重试取45，存活共享者仍看90，退出47。COW fork实测5表分配点，逐点失败并真正恢复fork/wait42；用户CowOom/LazyOom各触发1次退出-12，每次随后成功子进程写堆/wait43，其他任务继续。

T22先完整预热程序/数据缓存，再8轮：4页预约、2页物化、fork、READ跨页、父收缩、失败/成功exec、fd EOF、阻塞wait；每轮数据abcdef、退出73/44、任务1、Frame14、实际堆76048精确相同。Frame、堆与任务证据分开记录。

## eager/COW实际对比

|选定堆页/写入页|eager fork复制字节/新增数据页|COW fork复制字节/新增数据页|新增页表页（两模式）|写阶段COW复制页|峰值Frame eager/COW|
|---|---|---|---|---|---|
|4/0|49152/12|0/0|5|0|34/23|
|4/2|49152/12|0/0|5|2|34/25|
|4/4|49152/12|0/0|5|4|34/27|
|16/0|98304/24|0/0|5|0|58/35|
|16/8|98304/24|0/0|5|8|58/43|
|16/16|98304/24|0/0|5|16|58/51|

每行分别两次独立启动、相同程序/操作序列，只有fork策略不同，详细记录及原始日志在comparison/results.json及12个.log。fork复制字节含整个驻留用户空间（代码/rodata/栈/选定堆），不是仅选定堆；COW写阶段计数只测指定堆页，观测栈已预热。全部选定堆页写入仍可能优于eager，因为其他页面保持共享。峰值是单次启动全局Frame，不是全部内核RAM，也不是QEMU时间的硬件性能指标。各次reap恢复到本次fork前Frame/实际堆，最终全部任务退出Frame=0、data=0、实际堆=0。

## 普通Shell交付与限制

build/kernel.elf、kernel.bin最终为普通默认cow shell；build/fs-apps含22普通程序，build/test-memory-shell.img含22程序加默认数据文件。正常启动真实输出cowdemo父41/52、子43/51；heapdemo预约4页时驻留0，逐页初始零、隔离/回收/重新零；vmstat版本1/mode0，三个shell退出0。binary nm无frame_audit/test_hooks，这是静态构建证据；未声称在普通构建运行1100控制探针。最终normal-shell核、程序及日志哈希见normal-shell及final-integrity.json。原手动镜像仍旧，不会自动包含新应用；可安全重跑 `python3 scripts/test_memory_shell.py` 做独立演示。

只验证单核Sv39/QEMU、固定槽位、整数现场。没有硬件/多核/长时随机压力/外部学生验证。Bare阶段内核自身分页保护未改进；Frame注入不是全局Vec/Arc/文件系统分配和设备I/O恢复。没有通用malloc/free、页表主动剪枝、文件强停恢复、完整POSIX。更深表撤销分支和共享元数据alloc空指针并未逐点注入。旧MEMINFO和原应用升级路径验证，新BRK/VMSTAT演示要求新内核，旧内核ENOSYS不属于兼容承诺。COW/lazy功能已交付，后续可优先补上述窄失败证据及内核地址空间设计，不在本轮继续扩大范围。
