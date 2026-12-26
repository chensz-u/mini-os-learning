# MiniOS 实验总表（L01–L22）

[项目首页](../README.md) · [中文教程索引](../docs/index.md) · [架构与源码导航](../docs/architecture.md) · [ArceOS 迁移说明](../migration/arceos/README.md)

MiniOS 共包含 22 项递进实验：L01–L19 围绕原教学内核与共享组件展开，L20–L22 基于 ArceOS 迁移版练习日志断电恢复、匿名共享内存通信与限时等待子进程。

## 练习方式

建议在独立 `git worktree` 中切出对应基线标签或分支完成实验，避免覆盖主工作区：

```bash
git tag --list
git worktree add --detach ../mini-os-lab v0.1.0
```

L21 与 L22 在当前 `main` 上提供 `starter.patch`（仓库门禁 `make docs` 持续校验补丁可干净应用）；其余早期实验按各自 `README.md` 中的基线提交与检查脚本运行。

## 阶段 1 · 基础与裸机启动（M1）

| 实验 | 基线 | 核心任务与检查方式 |
| --- | --- | --- |
| [L01：值与地址](L01/README.md) | `lesson-07` | 宿主 C 程序；观察对象值、栈地址与合法指针边界 |
| [L02：十进制解析](L02/README.md) | `lesson-07` | starter / solution；手写无符号解析与溢出拒绝 |
| [L03：no_std 与 core](L03/README.md) | `lesson-07` | starter / solution；区分宿主标准库与裸机目标约束 |
| [L04：启动日志](L04/README.md) | `lesson-07` | starter / solution；核对入口运行位置与恢复路径 |

## 阶段 2 · 用户态与调度（M2）

| 实验 | 基线 | 核心任务与检查方式 |
| --- | --- | --- |
| [L05：write 边界](L05/README.md) | `lesson-13` | 运行与源码观察；核对系统调用参数、返回值与错误分支 |
| [L06：批处理故障](L06/README.md) | `lesson-13` | 运行与源码观察；触发非法指令/断点后确认后续任务续行 |
| [L07：yield 顺序](L07/README.md) | `lesson-13` | starter / solution；验证协作轮转与预期顺序失败 |
| [L08：时钟抢占](L08/README.md) | `lesson-13` | 运行与源码观察；不让出循环下的时钟中断抢占与 peer 推进 |

## 阶段 3 · 虚拟内存、进程与文件（M3）

| 实验 | 基线 | 核心任务与检查方式 |
| --- | --- | --- |
| [L09：页分配耗尽与回收](L09/README.md) | `lesson-21` | 受控页预算耗尽、地址唯一性与释放重用观察 |
| [L10：相同虚拟地址](L10/README.md) | `lesson-21` | 运行与源码观察；不同进程同 VA 映射与根页表切换 |
| [L11：用户参数跨页](L11/README.md) | `lesson-21` | 合法跨页读成功；首有效、末页无效缓冲区拒绝 |
| [L12：父子进程](L12/README.md) | `lesson-21` | 父子返回值、eager copy 隔离与 `exec` 返回值观察 |
| [L13：结束进程的回收](L13/README.md) | `lesson-21` | `exit` 释放页帧、`wait` 回收结果与多轮资源回归 |
| [L14：重启读文件](L14/README.md) | `lesson-21` | 同一镜像两次 QEMU 启动后的文件读回与摘要核对 |
| [L15：完整命令路径](L15/README.md) | `lesson-21` | 端到端跟踪 `shell -> fork -> 文件 exec -> exit -> wait` |

## 阶段 4 · 健壮性与离线一致性（v0.4–v0.5）

| 实验 | 基线 | 核心任务与检查方式 |
| --- | --- | --- |
| [L16：引号参数](L16/README.md) | `v0.4.0` | starter / solution；固定缓冲区命令行状态机解析 |
| [L17：资源用满与重用](L17/README.md) | `v0.4.0` | starter / solution；进程槽、fd 与请求长度限额回归 |
| [L18：阻塞 waitpid](L18/README.md) | `v0.5` 基线 | starter / solution；阻塞登记、完成唤醒、写回失败保留与 idle 解释 |
| [L19：位图与块归属一致性](L19/README.md) | 当前主干 | `labs/L19/check.py`；离线扫描镜像元数据与三类损坏检测 |

## 阶段 5 · ArceOS 日志恢复、共享通信与限时等待

| 实验 | 基线 | 核心任务与检查方式 |
| --- | --- | --- |
| [L20：日志重放中断恢复](L20/README.md) | ArceOS 日志盘 | `labs/L20/check.py`；实现恢复计划并对照 7 组 QEMU 断电证据 |
| [L21：共享内存请求与回复](L21/README.md) | ArceOS 无盘 Shell | `starter.patch`；实现阶段发布与共享字等待，验证 32 轮双向交接 |
| [L22：限时等待子进程](L22/README.md) | ArceOS 进程管理 | `starter.patch`；接入时钟中断与超时等待队列，验证超时与退出状态归属 |
