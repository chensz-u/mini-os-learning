# 2026-11-10：ArceOS exec 事务替换与参数边界

## 基线与范围

工作区 `mini-os-arceos`，分支 `migrate/arceos-20261109`，HEAD `4758ebb38997ddb49a467ed3b4505db259b799b9`。HEAD 不包含此前尚未提交的迁移工作，不能单独用它复现本轮。开始时保存 428 个源码路径、Git 差异、上一轮普通产物及磁盘哈希，位于 `.local-evidence/arceos-exec-2026-11-10/baseline*`。既有 staged 子模块及所有用户修改保留；本轮没有提交、推送、合并或修改标签。

继续使用 ArceOS v0.2.0 `7e52baa8bed7a9dbfc59acfb9e07d3f71551d651`、已固定的 axcpu 0.2.2 和独立 nightly-2025-05-20 工具环境。WSL 为 Ubuntu-C5-20.04，nice=19、CPU0、单构建任务；当前审计、普通构建和受控错误版本分别使用独立 target。QEMU 不接磁盘。

目标是把已存在的 fork/exit/wait 衔接到 exec，不引入第二套调度器或物理页分配器。当前依然使用内置 ELF 目录，未迁移原文件系统及 Shell。

## 获奖作品参考

[大赛公开清单](https://github.com/oscomp/os-competition-info/blob/main/os-kernel-winners.md)列出 Starry Mix 和 StarryX 为 2025 年内核赛道一等奖。比赛 GitLab 地址本次跳转登录；GitHub 连接器返回 403，匿名 REST 又遇到速率限制，随后通过公开 Git 读取 StarryOS 维护仓库。没有尝试绕过权限或更改账号设置。

实际阅读提交 `2e075accf4fb0aefdd1d252ebd9ccf29727d9923` 的 `kernel/src/task/user.rs`、`kernel/src/syscall/task/execve.rs` 和 `kernel/src/mm/loader.rs`，精确 URL 与内容哈希保存在 `reference.json`。设计观察与来源见[计划](../plans/2026-11-10-arceos-exec.md)。这是公开维护版本，不能当成 2025 年参赛快照；本轮没有编译或测试该外部项目。

实际借鉴的是用户现场、程序装载和进程资源的分层。没有复制源码，也没有把它的新 HAL 整体替换进已固定的底座。MiniOS 自己的失败契约要求保留旧程序，因此采用新空间准备完成后一次提交，而不是先清除原空间。

## 实现

|文件|改动与原因|
|---|---|
|`migration/arceos/src/exec.rs`|参数文本/指针数组复制、内置 ELF 选择、新地址空间和参数栈准备、可变返回现场分发；正式迁移验证入口与窄失败注入|
|`migration/arceos/src/process.rs`|提供经过 USER/READ 检查的复制边界，以及保留 PID、父子关系、任务与 Completion 的提交边界；继续保管地址空间所有权|
|`migration/arceos/src/userspace.rs`|新用户任务执行复制代码前同步本地指令获取；修正已经过时的用户复制注释|
|`migration/arceos/vendor/axcpu/src/{trap.rs,riscv/trap.rs}`|新增 RISC-V `SYSCALL_FRAME` 回调；exec 成功使用整个新现场，失败返回旧 ecall 后；其他 syscall 保持原路径|
|`third_party/arceos/modules/axtask/{Cargo.toml,src/api.rs}`|`uspace` 特性与当前任务页表切换接口，统一更新保存的根及硬件根，刷新 TLB；修改保存于正式补丁|
|`third_party/arceos/modules/axhal/linker.lds.S`|新增可变 syscall 回调的 linkme 段；未重写 trap 汇编|
|`migration/arceos/users/exec*.S`、`build.rs`|真实用户态命令、argv、极限参数、连续替换、异常退出与失败重试程序|
|`exec_acceptance.py`、`test_exec.py` 及已有 runner/fixtures|新增逐阶段、逐 PID 验收与正式负例，保留此前用户隔离、fork/wait 和失败矩阵|

EXEC=221 仍使用指针+长度的命令文本 ABI，最多 255 字节；EXECV=1008 使用 1—16 个用户字符串指针，各项最多 255 字节。空参数与带空格参数保持边界。没有把 Linux execve 的 argv/envp 约定静默套进 MiniOS。

新映像准备阶段的所有分配与用户读取先完成。提交时保持单核不可抢占，更新进程持有的空间、当前硬件页表根和 ArceOS 保存的根，然后替换返回现场，最后释放旧空间。成功直接返回新入口，不新增 PID、不另建等待对象，也不通过永不返回的入口函数累积内核栈。详细接口及阅读实验见 [EXEC.md](../../migration/arceos/EXEC.md)。

复制可执行字节之后使用 `fence.i`，依据 [RISC-V Zifencei 规范](https://docs.riscv.org/reference/isa/unpriv/zifencei.html)保证本 hart 的后续指令获取顺序。本轮只有 QEMU 运行及最终 ELF 指令检查，不声称已经验证真实硬件缓存或多核同步。

## RED、GREEN 与受控错误版本

1. `exec-red-target`：真实用户子进程调用尚未实现的 EXEC 后回到旧程序，退出 152；监督父进程退出 151，验收失败。新增功能前的 RED，不是上一轮已支持功能的故障。
2. `exec-first-target`：实现后新程序完成参数校验、yield、fork/wait 和退出，但旧验收器不认识新增阶段，报告 extra process events。保留原日志，不能将它记成完整 GREEN。
3. `exec-audit-green`：完成新验收规则后，命令替换与失败矩阵整体通过。
4. `execv-red`：新增 EXECV 用户探针在接口未接入时退出 152，父退出 151；接入后 `execv-green` 通过。
5. `saved-root-experiment`：只漏掉当前任务保存的页表根更新，保留硬件根切换。新程序能进入，但后续 fork/wait 中出现退出 153，父退出 151；验收拒绝。实验独立构建，结束后逐字节恢复 axtask 文件及两份补丁文件，`saved-root-negative.json` 记录恢复哈希全部一致。这是受控错误版本，不是对已发布内核的缺陷声明。
6. 后续参数上限、连续替换、替换后异常及模块分离分别通过定向目标验证，最终普通和审计运行见下表。

最初 `exec-red` 未启动目标：汇编器不接受前向标签差直接用作 `li` 立即数，已改为地址相减。另一次构建用错固定 axhal 的导出名称，纠正为 `axhal::asm`。这些构建错误、原始输出及退出码保留，未被当成目标系统的 RED/GREEN。构建失败时 runner 保留的旧 serial.log 也不是该次运行证据，以 `qemu_started=false` 为准。

## 验证内容

每次完整迁移启动先执行原基础、用户隔离、调度及进程阶段，再执行 exec：

- 父进程确实处于底座 Blocked 后，子进程才替换程序；父进程收取原子 PID。
- 新程序检查 argc/argv 字节、NUL、空参数、栈对齐、初始化数据、PID；经过 yield 后仍可执行，再 fork 一个子进程并正确 wait。
- 参数数组上限为 16 项，后 15 项每项 255 字节；目标程序逐字节检查，不仅核对数量。
- EFAULT、EINVAL、ENOENT、ENAMETOOLONG 分支覆盖外层/嵌套坏指针、数组越界、超长字符串、UTF-8 和命令解析错误。失败后旧 PID、数据与栈继续可用，再执行成功替换。
- 同一 PID 经 8 个链式映像再进入最终程序，共 9 次连续提交；每次新数据重新初始化，页表根链连续。
- 新映像首条非法指令只令该子进程退出 -4，父进程恢复并正常退出。
- 预热后八轮，检查任务槽清空、物理页及实际堆精确回到本阶段基线；没有放宽误差。
- 实测装载尝试为 12 个页分配点、1 个帧记录分配点。EXEC 逐点注入，EXECV 补首/末页与元数据点，共 16 次 exec 失败场景。每次必须真实触发并清除窗口，硬件根、进程根、槽数、页与堆均保持，随后由同一进程成功重试。

验收器使用完整字段并把 commit、rollback、错误返回、fork/park/exit/wait 绑定到相应场景及父子 PID；链式提交核对前一次新根等于下一次旧根。正式负例拒绝事件缺失/重复/跨轮搬移、错误 PID/ABI/cause、缺少触发/清除、资源不恢复及虚假的成功状态。原 panic/异常拒绝规则保持不变。

## 实际命令与证据

命令均通过 `.local-evidence/arceos-exec-2026-11-10/record_command.py` 保存 argv、开始/结束 UTC、退出码和原始日志。执行外层是既有 WSL、`nice -n 19 taskset -c 0`。

|检查|本轮结果|原始入口|
|---|---|---|
|`python3 migration/arceos/check.py --allocation-audit`|07:59:25—07:59:52 UTC，退出 0；包括原失败矩阵与新增 exec 场景|`audit-delivery.{json,log}`、`audit-delivery-runtime/`|
|`python3 migration/arceos/check.py`|08:01:26—08:02:05 UTC，退出 0；父环境故意设置 allocation-audit，入口覆盖为普通模式|`normal-delivery.{json,log}`、最终 `build/arceos`|
|`python3 -m unittest discover -s migration/arceos -p 'test_*.py' -v`|25 项通过；包含原 21 项和 4 项新增验收测试|`host-delivery.{json,log}`|
|迁移/底座格式、`make fmt`、`make docs`、`git diff --check`|收尾命令与退出码单独保存；不冒称重跑旧内核全套场景|同目录对应命令记录|
|普通控制符号、用户 ELF 嵌入及源码/运行产物关联|见最终机器可读清单|`normal-control-check.json`、`final-integrity.json`|

普通启动执行 390 个用户任务，审计启动执行 472 个；原用户阶段 97 个、原进程阶段 154 个（审计另有 34 个），exec 正常阶段 139 个（审计另有 48 个）。这不是 390/472 个独立比赛场景，也不是旧 MiniOS 的完整回归统计。

正常新 target 首次构建出现宿主与 WSL 文件时间相差约 0.18 秒的 make 提示；构建和 QEMU 均退出 0。没有修改系统时钟或重启 WSL。最终核对全新 target 的 ELF、objcopy bin、实际启动记录与源码哈希，不能只凭文件修改时间判断构建归属。

## 剩余范围与交付

完整源码快照、差异、上游补丁状态及正常/审计 ELF、bin、日志哈希由 `final-source.zip`、`final.patch` 和 `final-integrity.json` 关联。最终保留普通构建，分配注入状态及 exec 控制标记不进入普通内核。构建脚本虽然生成审计专用用户 ELF，是否进入普通内核另按实际字节嵌入核对。

两个手动磁盘开始状态：`mini-os-v04/build/fs.img` 不存在；`mini-os-learning/build/fs.img` SHA256 为 `05e3470688980223d43a202ef893a7c06d26005d7b212945b6825c11676d465d`。结束状态保存在最终清单。没有连接、格式化、更新它们，也没有重启 WSL、升级共享工具或修改其他项目。

仍未迁移 COW/按需堆、easy-fs、fd/pipe/cwd 和原 Shell；没有动态链接、envp、多线程 exec、多核、浮点或完整 Linux/POSIX ABI。没有运行比赛官方测试集、真实板卡、旧镜像升级或远程 CI。公共 learning-core/mini-abi 未改变，公共 Rust 宿主测试沿用仍有效的历史证据，本轮只统计实际运行的 25 项迁移宿主测试。

下一阶段以现有明确所有权为基础迁移 COW：先记录 eager fork 的复制页数与峰值，再设计共享数据页引用、只读映射及写故障的可失败拆分；不应仅把 PTE 改成只读就宣称完成 COW。文件层之后再接入实际可执行文件目录，届时重新检查参数、路径、fd 继承与失败事务。

## 收尾核对

格式、文档及主仓库和上游补丁的差异检查均退出 0；文档检查统计为 124 篇。普通 ELF 为 `16b762cc3a08fc77daea341f0c1646e1f87a7daa5faef37fc0fdb6458d3bc26e`，审计 ELF 为 `2191a86e4f47b43be03bf28fe09ab4eee070c9c65d8f3f9538a8c8a6435bf896`。普通内核实际嵌入 26 个用户 ELF，三个分配失败专用程序未嵌入；相关注入符号和控制标记均不在普通内核中。两种最终运行记录中的源码输入哈希均与交付源码一致。

证据整理脚本存在命名冲突：命令包装器把同名 `baseline.json` 覆盖为命令回执。原始 428 路径的 `baseline-source.zip`、`baseline.patch` 和记录磁盘哈希的 `baseline.log` 未受影响。`baseline-recovered.json` 从原始快照重新计算源码哈希，并明确标注恢复来源；它不是运行开始时保存的原始 JSON。首次冻结失败和随后处理非对象 JSON 时的整理失败均保留，最终冻结成功。这个问题影响证据清单整理，没有改变源码、目标系统运行或原始串口日志。
