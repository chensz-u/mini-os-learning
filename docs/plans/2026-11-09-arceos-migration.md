# ArceOS 直接迁移计划

目标：以官方 ArceOS 为实际运行底座，逐步承接 MiniOS 现有功能。现有 MiniOS 保留为兼容性对照；不在原手动磁盘上试验。

架构：ArceOS 提供启动、HAL、物理内存和内核线程；MiniOS 保留独立用户地址空间、系统调用契约、进程与文件语义。ArceOS 的 axstd::process::exit 关闭整机，不能直接替代 MiniOS 用户进程 exit；内核线程 join 也不能视为 waitpid 迁移完成。

依赖：ArceOS v0.2.0，提交 7e52baa8bed7a9dbfc59acfb9e07d3f71551d651。按上游要求使用 nightly-2025-05-20，工具链与构建缓存独立于现有项目。

1. 建立独立工作区与固定上游子模块，保留许可证和来源。
2. 构建真实 RISC-V ArceOS 镜像，复用 learning-core 与 mini-abi，在目标系统验证解析、分配及内核线程执行；保存命令、ELF和串口日志。
3. 对照现有 trap、Sv39、COW/按需堆，设计用户地址空间与任务上下文接口。避免同时启动两个调度器、页分配器或定时器处理器。
4. 在新底座运行最小用户 ELF，再接入 fork/exec/exit/wait；保留现有 ABI，逐项迁移目标测试。
5. 适配 VirtIO 块设备及 easy-fs，再迁移 fd、管道、目录/cwd 与 Shell。ArceOS 默认文件系统不等价于 MiniOS 原磁盘格式，禁止直接挂载原手动镜像。
6. 新旧底座分别跑适用测试与旧镜像升级，确认能力对齐后才考虑替换默认入口。

本轮优先完成第1、2步并调查第3步。完整用户态、COW、文件系统和 Shell 的迁移在没有真实运行证据前均记为未完成。网络、多核和GUI不进入首轮迁移范围。

## 已核对的迁移接口（固定 v0.2.0）

|现有 MiniOS|ArceOS 接口|迁移要求|
|---|---|---|
|entry、SBI、timer、trap.S|axruntime、axhal、axplat、axcpu|由新底座统一初始化；不同时保留两套 timer/trap 注册|
|Memory、Frame、页表|axmm::AddrSpace、axalloc、axhal::paging|所有权统一后接入COW；不能让旧Frame分配器再次管理同一物理区间|
|独立用户页表|axmm::new_user_aspace|接口会复制内核映射；与现有低地址恒等内核映射及独立内核页表模型不同，需要重新验证权限与切换|
|用户现场、U态入口|axhal::context::UspaceContext|RISC-V enter_uspace需要所属任务内核栈顶，不能用旧的全局共享栈套接|
|调度时页表切换|axtask::TaskInner::ctx_mut + TaskContext::set_page_table_root|创建任务时绑定地址空间；让底座切换SATP，不能另外偷换SATP却不更新上下文|
|系统调用分发|axhal::trap::SYSCALL|当前axcpu取第一个handler，必须保证注册且仅注册一套；ABI编号由mini-abi保留|
|用户缺页|axhal::trap::PAGE_FAULT、axmm分配映射|现有COW/按需堆不能直接等同于Backend::Alloc；需保留引用所有权、失败回滚和权限逻辑|
|退出/等待|axtask::exit/join + MiniOS进程状态|线程终止只是底座能力；父子关系、Zombie、waitpid写回失败仍由进程层负责|
|用户缓冲区复制|AddrSpace::read/write 等|这些底层复制不等价于系统调用权限检查。UspaceContext初始化SUM=true，与旧MiniOS无SUM的保护模型不同，需要显式设计和负例验证|
|文件描述符与easy-fs|axdriver块设备接口 + MiniOS文件层|保留fork共享偏移、exec继承fd、unlink最后引用语义；不直接套用默认axfs磁盘布局|

本表来自固定上游源码及其锁定axcpu 0.2.2；只是已核对的接口和约束，不代表迁移代码已经实现。后续第一项应为单个用户ELF的GETPID/EXIT闭环，再验证用户异常不会关闭整个系统，之后扩展到多进程与COW。

2026-11-10 进展：单用户 ELF 的 GETPID/EXIT、Rust 用户探针和四类页异常隔离已在新底座通过；初始现场改放任务扩展，SUM 保持关闭，监督回收使用独立通知。详见[用户态记录](../iterations/2026-11-10-arceos-userspace.md)。非页异常、OOM、完整进程生命周期和文件系统仍待实现或验证，不能将本表全部标为完成。

2026-11-10 后续进展：非法指令和断点隔离、用户装载与任务准备的可失败分配、eager fork、exit、指定/任意子进程等待、实际阻塞与孤儿回收已完成目标系统验证。底座仍统一提供物理页分配和调度；用户页所有权由 `UserMemory` 管理，固定上游修改由可重放补丁保存。详见[失败处理与进程迁移记录](../iterations/2026-11-10-arceos-failure-process.md)。下一步是 exec 的事务性替换与失败时旧进程继续运行；此后再处理 COW/按需堆及文件层，不能把部分可失败分配等同于全局 OOM 可恢复。

2026-11-10 exec 进展：EXEC/EXECV 从内置 ELF 目录进行事务性替换，参数、原 PID/等待对象保留、连续替换、异常退出及分配失败恢复已接入目标验证，见[exec 记录](../iterations/2026-11-10-arceos-exec.md)。当前没有磁盘执行、动态链接或完整 Shell。后续先完善页所有权以支持 COW/按需堆，再迁移块设备和原文件语义；参考项目的功能清单不是本项目已经通过的证据。

2026-11-10 COW 进展：默认 fork 改为共享数据页、独立页表；用户写缺页与内核 wait/TASKINFO 写回统一使用可失败准备，失败保留原映射、引用及退出记录。新增 Rust 用户64轮生命周期、跨页失败与 eager/COW 页数对照，见 [COW 记录](../iterations/2026-11-10-arceos-cow.md)。懒堆尚未接入；需要先解决在用页表的新分支撤销和 Frame 列表扩容事务，不能照搬当前“销毁完整临时空间”的失败回收。
