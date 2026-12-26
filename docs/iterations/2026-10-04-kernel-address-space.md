# 2026-10-04 教学内核地址空间升级记录

本轮在 mini-os-v04 本地 feat/v04、HEAD dcaa45bae62611e40967f2fd9b78bd622b2ab71d 上实现独立内核 Sv39、分段权限、受保护共享栈和异常过渡。面向项目开发与复现实验留档，不将教学系统称为生产内核。最终验证结果和交付完整性在本文末尾记录；开发中失败不能算作通过。

## 基线、环境与执行范围

起始248文件与上一轮 vm-boundary-fixes 的交付版本一致，基线差异 SHA256 1106d2d82177cda43a8f96c2b0c20b0fc9c4edfd6b50bd79a6bfabff4be3db69。所有既有 COW/lazy、sbrk、T17/T18、fd及回滚工作和历史报告保留。证据目录 `.local-evidence/kernel-address-space-2026-10-04/` 的 source/、source-manifest.json、baseline.patch、status.txt、HEAD.txt、branch.txt、historical-* 和 initial-session-summary.md 保存运行前状态。

专用 Ubuntu-C5-20.04/root，实际 rustc1.85.0、QEMU4.2.1、WSL内核6.6.87.2。nice19、CPU0、CARGO_BUILD_JOBS=1；当前构建目录 `/root/.cache/minios-kernel-address-space-2026-10-04-target`。对比另外使用 -cow/-eager，升级历史源码使用独立临时 old-target。执行前清除轮次/矩阵缩短变量，正式默认T14=1000、T18=8、T19limit0/repeats2。未安装升级共享工具、重启WSL、停止其他任务或修改其他项目。

主仓库手动磁盘 SHA256 应保持 05e3470688980223d43a202ef893a7c06d26005d7b212945b6825c11676d465d；优化工作区 build/fs.img 不创建。所有磁盘会话均来自运行器的独立测试镜像，升级在临时镜像内操作。没有提交、推送、PR、发布、main合并或标签移动。

## 架构与所有权

选择限定范围的身份映射，延续物理页访问和 VirtIO IdentityHal。链接器导出实际页对齐边界，分别映射 text RX、rodata R、data/bss RW、8MiB分配池 RW、64KiB主栈 RW、16KiB应急栈 RW、异常过渡代码 RX和数据 RW。所有内核叶 U=0、预置A/D、没有RWX；普通用户VA不映射进内核。MMIO仅含fs::init实际探测的八个VirtIO页0x10001000..0x10009000，串口走SBI无需UART映射。主栈下4KiB guard完全无PTE，不被任何RAM宽映射覆盖。

先完成allocator初始化，再建立并启用内核页表，之后才初始化文件系统与用户空间。启动审计递归遍历实际已安装树：拒绝大叶、未知范围、非身份别名、错误权限/U/A/D、用户VA及guard映射；同时进行真正的text/rodata读、普通数据/堆/栈读写。用户树也实际遍历，叶必须对应所属UserPage或两张全局过渡页，检查权限及COW软件位，拒绝其他内核、MMIO、大叶和WX。

两页全局过渡区域在用户/内核树中以同一身份VA映射，U=0。过渡现场为272字节 Context（32个整数、sstatus、sepc），后接内核/用户satp、主栈、Rust入口、内核stvec及kernel gp/tp。入口通过sscratch交换用户sp，先完整保存整数现场，才加载内核token并sfence；随后更新stvec、恢复kernel gp/tp、切主栈调用Rust。调度只保存选中用户token，不切页表。Rust返回Task.ctx指针，汇编在内核树下复制到过渡页，然后在最后受控位置切用户satp、sfence、恢复寄存器并sret。无高地址别名，不依赖la跨别名重定位。

入口/返回状态表和图见[设计说明](../design/kernel-address-space.md)。内核SIE与SUM保持0，返回清SPP/SIE/SUM并置SPIE；用户可被timer抢占，内核不被中途抢占。用户异常以已保存SPP=0不变量辨别，Rust入口和调度/idle均校验实际内核token。保存的用户token还必须等于当前任务所属根，防止选错地址空间。成功缺页不推进pc，仍重试原指令。

过渡页、栈及guard由ELF静态保留，整次运行常驻，不消耗Frame对象；不能冒充页表计数。全局内核Memory独占常驻表Frames，任务只拥有用户根/中间表及SharedFrame引用。exec/exit只释放任务资源，不能释放当前CPU使用的内核树。MEMINFO与VMSTAT V1布局、字段含义和BRK ABI不变，global_table_frames自然包含常驻内核表。最后任务结束必须Frame回实际常驻基线、data=0且仍处于内核token；T23实际堆回初始化后的准确基线。Shell直接shutdown时自身仍活跃，单独记录kernel/resident/frames/active，不伪造“自身已回收”。

## 用户访问与设备兼容

READ/WRITE、TASKINFO/MEMINFO/VMSTAT、READDIR、exec参数、wait状态、COW/lazy仍通过统一prepare和受控物理页复制，不直接解引用用户VA，也不开SUM。准备、发布与失败撤销顺序未重写：读文件先准备目的页再推进偏移，wait先写回再收Zombie，多页准备失败不部分提交。物理Frame/引用元数据失败窗口继续限定任务和操作。

IdentityHal地址转换未改：堆、主栈及DMA缓冲区在真实内核树中均VA=PA、RW/NX。实际VirtIO挂载、磁盘写入、正常关闭及重启读取验证该假设；不是只凭注释认定DMA正确。

## 硬件保护与整数现场场景

T24—T29编号在基线中未占用。T24写text、T25写rodata分别先读原值再写回原值；旧Bare机制的两个真实会话到达AFTER，要求硬件故障的测试按预期RED。新版store page fault为15。T26在页对齐堆内写受控32位ret指令、fence.i后跳转，NX故障为12。T27把sp移入guard并执行store，故障15，独立kernel_trap先切应急栈再读取cause/sepc/stval/SPP/satp，打印后确定性关闭。诊断不分配内存，第二次诊断故障只输出最小SBI标记并关机；该双异常兜底未另行强制触发。

验收匹配完整字段，要求单一前标记、cause、PC、stval、SPP=1、Sv39=8及kernel token完全相符，禁止AFTER/panic和超时通过。PC从实际链接探针符号核对，并反汇编确认store；NX PC等于受控堆指令地址。目标范围与当次映射摘要对应，不绑定固定PC、物理地址或堆数值。

T28通过启动argv传入实际内核text、rodata、heap、过渡code/data地址，对每类各执行read/write/execute，15个独立子进程硬件故障13/15/12并退出-11。父进程阻塞等待；每阶段校验故障PC/目标、U态/Sv39、退出顺序及Frame/实际堆精确恢复。启动与故障token不同于kernel token，任务地址空间不串用。

T29私有汇编设置并快照全部整数寄存器：每种边界检查除a0外31个寄存器，a0按该操作返回约定单独核对；sp与进入前记录一致，gp/tp也设哨兵。覆盖ecall、yield、真实timer期间、lazy读缺页、COW写缺页、fork父/子返回、阻塞wait42和成功exec43。exec用私有startup在Rust前快照新现场，29个非sp/a0/a1寄存器须为0，argc/argv及sp对齐符合新Context。此私有入口、程序与统计均不进入正常Shell构建。

## 开发中失败及修正

证据中的 old-protection-red/old-rodata-red 是旧机制真实不保护的对照。最早T24没有单独ELF归档，保留源码/日志/差异；T25及加入归档后的会话保存实际ELF和摘要，不能补造早期hash。

新场景开发还出现接入脚本重复替换、T28未注册、测试调用不存在getppid、argc仍为1及arg参数顺序错误、T29遗漏磁盘exec查找入口；均定位并修正测试接入，不描述成原内核缺陷。T28验收负例先RED5次错误接受，再加强阶段关联GREEN。CRLF导致新映射审计不匹配，增加正式CRLF回归并规范化。一次新增data=0断言错误放进idle，T17真实panic暴露后将其移到全部任务结束分支，等待资源不应提前释放。首轮完整验收在T11把直接shutdown误判成全部任务自然退出，新增单独关机合同及宿主负例，保留自然退出的严格回收断言。

过渡数据调整到堆前，避免NOLOAD堆后PROGBITS造成8MiB二进制空洞；权限/共享所有权不变。所有开发失败日志仍保存，不当成最终通过证据。

## 修改入口和证据协议

os/linker.ld、mm/kernel.rs、mm.rs、main.rs建立和审计内核树；trap.S、legacy_trap.S、trap.rs、task.rs负责新切换/历史入口/idle/资源；syscall.rs加真实关机token记录；protection_probe.rs仅故障构建。os/build.rs和user/build.rs控制私有探针编译；vmprotect/regcheck/reg_exec及register_*只用于T28/T29。build/run/windows脚本、cases、test与kernel_acceptance、test_memory_shell/test_upgrade接入并保存每次实际内核、命令、退出/超时和日志hash。旧T17/T18、Frame与VM断言保留；T08/T23零全局Frame假设改为实际内核常驻基线，回收与堆仍精确校验。README与设计文档区分旧Bare教学快照与新版实现。

统一命令前缀为 `wsl -d Ubuntu-C5-20.04 -u root -- env PATH=/root/.cargo/bin:/usr/bin:/bin nice -n 19 taskset -c 0 python3 .local-evidence/kernel-command.py <证据名> <命令>`。commands.json存UTC起止、argv、环境与退出码；各命令有.log/.exit/-source.json/-diff.patch/-artifacts.json。实际QEMU每次启动另存.case.run.json/.kernel.elf/.log，T11两次启动分别保留。最终结果集合与源哈希关联由final-integrity和result-association核对。

本轮不验证真实板卡、多核、浮点/向量上下文、内核中途抢占/睡眠、任意内核故障恢复、完整KPTI或侧信道防御；应急诊断只对已测guard/保护探针成立。静态身份映射分配池仍是统一内核RW页，并未隔离内核对象。预设A/D、无ASID优化、单核全量sfence；不将权限成立推导成防御所有攻击。

## 最终实际执行结果

2026-10-04在专用WSL环境以单任务、nice19、CPU0执行。`full-suite-kernel-final make test`退出0，T01—T29及P01共30项均通过，没有缺项、重复或旧结果补位。T02仍要求 intentional panic；T07仍是持续运行观测，QEMU达到观测期限由运行器终止，原始退出-9/timeout=true不是自然退出成功。其余场景QEMU退出0且未超时。T11为同一独立磁盘的两次启动，另存两份实际ELF/命令/日志，综合日志不冒充一次启动。

正式配置T14=1000、T18=8、T19 repeats=2/limit=0。每项构建的fork模式写入日志：T16/T19为eager，其余28项为cow（早期无fork课也记录构建配置）。T19实测small fork/exec各18次分配、large各20次；160个注入点会话中152个真实失败和8个成功边界，160次恢复均校验内存/fd/亲子关系。未沿用旧17/19次数。T21实际非空undo installed=1/undone=1、两分支缺失、窗口清除及abcdef同空间成功重试；lazy/COW单页和跨页第二metadata失败也精确恢复。

完整验收结束后，T29子进程COW写后补一条实际`byte(base)==91`断言，原有寄存器/父页为0检查不变。`qemu-reg-value-final`实际重跑T29退出0。其余内核、用户库和运行器没有在完整回归后变动，最终关联清单为其余29项使用完整验收快照，T29使用增强断言后的独立快照；不把第一次T29日志说成最后源码的执行。

交付附加`git diff --check`先退出2，指出本轮脚本编辑留下的两处EOF空行；只删除test_harness.py/windows.ps1末尾多余空行后退出0。运行器逻辑未变，完整验收源码hash可通过恢复这一个EOF换行精确核对；记录这一纯空白差异，不声称文件摘要完全相同。

以下命令均通过统一前缀执行，原始完整argv、UTC、退出码、源hash、差异位于commands.json及同名证据文件。

|证据名|实际命令|退出与目的|
|---|---|---|
|qemu-final-smoke|python3 .local-evidence/target-kernel.py T08 T24 T27 T29|0，新地址空间/保护/坏栈/现场smoke|
|full-suite-kernel-final|make test|0，全部30场景、默认长测试|
|qemu-reg-value-final|python3 .local-evidence/target-kernel.py T29|0，最终子页实际写入断言|
|qemu-comparison|python3 scripts/compare_fork.py --out .local-evidence/kernel-address-space-2026-10-04/comparison|0，12个独立目标系统启动|
|qemu-upgrade|make upgrade-test|0，六个独立升级/兼容/重启会话|
|qemu-normal-shell|python3 scripts/test_memory_shell.py|0，三个普通内存程序和正常构建检查|
|delivery-gates|make host-test fmt docs|0，54 Rust/32 Python，格式通过，95文档/8 Mermaid链接通过|
|final-integrity|python3 .local-evidence/finalize-kernel.py|0，哈希/时间/集合/边界核对|

12次对照同一组cow/eager的用户ELF摘要相同，分别使用独立target。4页场景eager复制49152字节/12数据页，COW fork复制0字节/0数据页；16页为98304字节/24页对0/0。两模式本轮新增页表均6页。COW写0/半数/全部时复制0/2/4与0/8/16页；实际Frame峰值4页组34/36/38，eager45；16页组46/54/62，eager69。所有对照的收取后资源精确回基线；结束Frame=9/data=0/实际堆=36992与baseline相等。峰值包括常驻内核表，不能直接与旧Bare绝对数比较，也未测板卡时间提升。

升级重跑因为用户startup、共享构建和新trap接口改变：v0.3独立target和临时镜像，22程序更新、中文/空格/历史命令、新应用配旧内核fallback、旧用户数据和只读重启摘要均通过。T11另验证普通文件创建/读/正常shutdown/同盘重启保留；不使用手动镜像。

最终正常Shell实际运行cowdemo、heapdemo、vmstat均exit0，默认mode=0，22个普通程序，私有vmprotect/regcheck/reg_exec未打包；nm检查frame_audit/test_hooks/missing_tables/protection_probe/寄存器入口/切换统计符号不存在。`build/kernel.elf`及kernel.bin保留该普通构建，ELF段表、符号及反汇编在证据目录。分段PTE审计、启动satp和正常关机内核token可从memory-shell.log复核。

`result-association.json`逐项关联源码快照、原始日志、每次QEMU命令/实际ELF摘要、UTC和退出语义。`final-integrity.json`记录集合、差异、资源配置、正常产物和原磁盘摘要；delivery-source-manifest及delivery-source包含最终未提交/未跟踪源码。原主仓库手动fs.img保持SHA256 `05e3470688980223d43a202ef893a7c06d26005d7b212945b6825c11676d465d`，改进目录手动fs.img仍不存在。HEAD、分支及发布/课程历史保持，未执行提交、远程写入、合并或标签移动。

本轮交付为经过目标系统验证的教学内核地址空间升级。Bare仅用于启动启用内核表之前和T01—T07历史无分页课；新版用户/trap/Rust/调度/idle路径已移除Bare及宽RAM RWX。限制保持前节所列，验收完成后停止，不追加其它架构或功能。
