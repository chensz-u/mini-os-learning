# ArceOS exec 事务迁移

## 参考与取舍

[大赛公开获奖清单](https://github.com/oscomp/os-competition-info/blob/main/os-kernel-winners.md)将 Starry Mix、StarryX 列为 2025 年内核赛道一等奖。比赛 GitLab 页面本次跳转登录，不能把未读取的参赛源码作为实现依据。

本次实际阅读 StarryOS 公开维护仓库提交 `2e075accf4fb0aefdd1d252ebd9ccf29727d9923`：

- [用户线程循环](https://github.com/Starry-OS/StarryOS/blob/2e075accf4fb0aefdd1d252ebd9ccf29727d9923/kernel/src/task/user.rs)把用户现场和 syscall、缺页、异常返回原因分开处理。
- [execve](https://github.com/Starry-OS/StarryOS/blob/2e075accf4fb0aefdd1d252ebd9ccf29727d9923/kernel/src/syscall/task/execve.rs)分别处理参数、地址空间、线程及进程资源，并设置新入口和栈。
- [装载器](https://github.com/Starry-OS/StarryOS/blob/2e075accf4fb0aefdd1d252ebd9ccf29727d9923/kernel/src/mm/loader.rs)负责 ELF 映射与参数栈。

这些是当前维护版本的源码观察，不是对其所有失败路径的审计，也不证明与 2025 年提交完全一致。MiniOS 借鉴职责分离，不复制源码或把该项目的新 HAL 整体移入已固定的 ArceOS v0.2.0。

## 本轮设计

保留 EXEC=221 的 MiniOS 命令文本 ABI：a0 为地址、a1 为长度，最多 255 字节；复用已有有界命令解析器，支持引号和空参数。无效指针返回 EFAULT，错误命令返回 EINVAL，未知名称返回 ENOENT，装载分配失败返回 ENOMEM。先以内置 ELF 目录替代未来文件层；不声称支持磁盘执行、execve 的 Linux ABI 或完整原 Shell。

1. 从旧地址空间复制并验证命令，准备全新的 UserMemory、参数栈和 TrapFrame。此阶段不改变进程记录、PID 或当前页表。
2. 所有可失败操作完成后，在单核不可抢占区内切换进程所有的地址空间、当前硬件根页表与 ArceOS 保存的任务根页表，再替换 syscall 返回现场。旧空间在新根生效后销毁。
3. PID、父子关系、任务及 Completion 保持原对象。错误路径返回原 ecall 的下一条指令，用户数据与栈保持可用；成功不回到旧程序。
4. 当前 axcpu SYSCALL 回调只能借用不可变 TrapFrame。新增窄范围可变 syscall 回调，明确由它负责成功现场或错误返回的 PC；不通过转换共享引用写入现场，也不改其他 syscall 的原约定。
5. 底座增加当前任务页表切换接口，统一更新保存的上下文和硬件根，避免首次运行成功、调度回来却恢复旧页表。

新程序实际核对 argc/argv、空参数、数据初始化、PID，并在 yield 和 fork/wait 后继续运行，证明新现场不是只执行第一条指令。父进程先阻塞、子进程再 exec，退出后原父进程正确恢复。预热后重复八轮并比较页与实际堆；失败注入只在测试特性中启用，逐点检查触发、旧根保留、资源恢复及同进程重试。

完整替换任务的方案会改变 PID/等待对象，不采用；直接在原地址空间清除再装载不能满足失败时继续运行，不采用。多线程 exec、COW、动态链接、文件句柄及 Shell 留待对应模块迁移。

## 参数数组与指令可见性

同时承接 MiniOS 的 EXECV=1008：a0 为用户指针数组，a1 为参数个数（1—16），每个字符串最多 255 字节。数组范围、嵌套指针、终止符与 UTF-8 先验证，再准备映像；参数不拼回命令文本，所以空参数和含空格参数不丢失。第一项超长返回 ENAMETOOLONG，其他项超长或非法 UTF-8 返回 EINVAL，缺少可读内存返回 EFAULT。

新代码写入物理页后、用户开始执行前使用本地 `fence.i`。这是 [RISC-V Zifencei 规范](https://docs.riscv.org/reference/isa/unpriv/zifencei.html)要求的指令可见性顺序；QEMU 通过不能代替真实硬件指令缓存一致性验证。本轮仅单 hart，不声称解决多核指令缓存同步。

参考源码的 `ElfLoader::load` 使用原地址空间的 `clear()`，随后继续映射。这里只记录源码调用顺序，没有运行它的失败实验，不能据此宣布该项目存在已复现缺陷。MiniOS 的本轮要求是失败时保留旧进程，因此采用独立新空间准备，并用自身目标测试验证回滚。

## 后续 COW 迁移的源码对照

本轮收尾另读取同一固定提交的 [CowBackend](https://github.com/Starry-OS/StarryOS/blob/2e075accf4fb0aefdd1d252ebd9ccf29727d9923/kernel/src/mm/aspace/backend/cow.rs)、[后端接口](https://github.com/Starry-OS/StarryOS/blob/2e075accf4fb0aefdd1d252ebd9ccf29727d9923/kernel/src/mm/aspace/backend/mod.rs)及[用户内存访问](https://github.com/Starry-OS/StarryOS/blob/2e075accf4fb0aefdd1d252ebd9ccf29727d9923/kernel/src/mm/access.rs)。原文与哈希保存在本轮证据目录的 `cow-reference.json`；以下是设计调查，没有实现新 COW 功能。

StarryOS 将逻辑映射权限与实际页表权限分开：`clone_map` 共享物理页、去掉写权限；`handle_cow_fault` 在只有一个引用时恢复权限，多引用时另分配并复制。`BackendOps` 将区域映射、物化和克隆分离。其引用表、文件后端和 `PageTableCursor` 属于该维护版本的接口，不能直接套入 MiniOS 固定的 ArceOS v0.2.0。

当前迁移代码需要处理三个相连的边界：

1. `UserMemory::try_clone` 现在逐页分配复制，`Frame::drop` 无条件释放所持物理页。共享之前必须替换这个唯一所有权模型，并明确引用元数据分配失败时谁回收已经取得的页。保留现有 eager 实现作为比较基线，先测复制页数和峰值，尚未取得这些性能数据。
2. 当前 `userspace::page_fault` 将用户页异常统一终止为 -11。后续只能对逻辑允许写入的 COW 页处理写缺页；代码只读、无效地址和执行权限异常仍须拒绝。成功拆分需刷新相关 TLB；失败不能提前改变旧共享页内容、引用或权限。
3. `wait` 状态与 `TASKINFO` 通过内核直接映射写入用户物理页，不依赖用户写指令触发缺页。只加用户缺页处理会遗漏这条路径；继续检查实际 PTE 的 WRITE 又会把合法 COW 目标误报 EFAULT。因此需要可失败的用户写入准备接口，以逻辑权限校验并完成整个范围的拆分，然后才写回和消费 Zombie。跨页准备的第二页失败时不能留下第一项业务副作用。

参考实现也在用户访问层组织权限检查、物化和受控缺页；MiniOS 采用哪种接口仍需结合自己的直接映射复制方式决定。本轮没有复现或评价参考实现的 OOM 回滚、引用计数上限或并发行为，也没有把源码阅读当作性能证据。
