# v0.5 COW 与按需用户堆设计及执行清单

普通fork默认cow，FORK_MODE=eager仅作为同一内核的构建对照。T16/T19原有eager复制点矩阵显式保留；新增场景覆盖默认cow构建失败、用户缺页和内核缓冲区失败。

用户页使用单核引用计数SharedFrame，引用元数据独立可失败分配，最后引用释放物理页；页表独占。UserPage保留逻辑权限和cow状态，PTE.W暂时关闭并用RSW位标记，真正只读页永不升级。子表和全部引用构建成功后提交父PTE，随后任务发布无分配步骤。

用户缓冲区prepare先验证完整逻辑范围，暂存全部新Frame及元数据，再准备页表；新中间表有撤销日志。全部成功后复制/替换用户页、更新PTE、sfence.vma。第二页失败释放暂存页并恢复新页表项，当前页引用和逻辑范围不改变。READ/终端输入/wait在准备后才消费外部状态；errno保留EFAULT/ENOMEM。

heap_base取ELF段最高结束地址向上对齐，heap_limit=STACK_BOTTOM-PAGE。brk扩大仅登记范围，访问时清零物化，堆不可执行。收缩释放完整离开范围的物化页，最后部分页保留（硬件页粒度）；内核访问遵守字节break。空页表及Vec容量可保留到地址空间销毁，统计区分用户数据页与页表。

BRK=214，查询0返回break，合法调整返回新break，非法EINVAL；sbrk成功返回旧break。VMSTAT=1005，V1独立结构，调用要求正确结构长度/版本。旧MEMINFO完全不扩展。全局累计复制/延迟事件不与当前资源基线混比；每地址空间计数exec重置，fork子从0计数，观测缓冲区先预热。

- [x] A：共享所有权、cow构建、用户store缺页；先真实QEMU RED/GREEN，再统一内核缓冲区准备。
- [x] B：brk/sbrk、lazy故障、跨页访问、收缩、fork/exec/exit整合。
- [x] C：cowdemo/heapdemo/vmstat正常程序、T20起功能/失败/组合场景，独立测试控制。
- [x] D：旧回归、新场景、相同工作负载eager/cow实测、独立正常shell实际演示及相关升级，最终保留cow shell。

验证证据保存在`.local-evidence/cow-lazy-heap-2026-10-04/`，不改主仓库磁盘或历史标签，不提交/上传。

VMSTAT V1当前为23个usize（RV64=184字节）。last_fork_data/tables/bytes在成功fork提交时记录，排除返回用户态后的栈COW；失败fork不更新此快照。peak_frames为本次启动以来全局峰值，对比每个数据规模/写比例使用独立启动。Frame不包括VirtIO DMA及任意内核分配，MEMINFO.used才是实际buddy堆占用。

新内存演示依赖v0.5的BRK/VMSTAT；旧内核会返回ENOSYS，不承诺新演示在旧内核执行。原有lifecycle等应用及WAITPID兼容封装继续保持升级路径。共享元数据使用单核手动引用计数：alloc失败时释放局部Frame；clone只增引用数，不分配。Vec均在事务提交前try_reserve；OPEN中的Arc以及文件系统内部任意分配/设备错误并未变成通用可恢复OOM机制。
