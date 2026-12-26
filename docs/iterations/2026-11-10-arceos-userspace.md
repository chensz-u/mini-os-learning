# 2026-11-10：ArceOS 用户 ELF、系统调用与回收

## 基线和范围

工作区 `mini-os-arceos`，分支 `migrate/arceos-20261109`，HEAD 仍为 `4758ebb38997ddb49a467ed3b4505db259b799b9`。上轮新增的迁移目录、README、第三方说明、计划和记录均未提交；`.gitmodules` 与子模块 gitlink 已暂存。本轮保留这些修改，不提交或上传。

ArceOS 继续固定官方 v0.2.0，提交 `7e52baa8bed7a9dbfc59acfb9e07d3f71551d651`。上游源码未改。新代码位于迁移入口，不修改旧 MiniOS 的调度、COW、文件系统或默认 make 运行入口。

开始时间为 2026-11-10 03:19:59 UTC（北京时间 11:19:59）。证据目录 `.local-evidence/arceos-userspace-2026-11-10/` 保存开始时的 HEAD、Git 状态、diff、未提交源码 ZIP、手动磁盘状态和完整上轮运行目录。历史通过不计入本轮结果。

## 实际完成

迁移内核通过 `learning-core` 校验 ELF，使用 ArceOS 用户地址空间、任务内核栈和上下文切换进入 U 态。GETPID=172、EXIT=93 与原 ABI 编号一致，未知调用返回 ENOSYS=-38。系统调用退出只终止该用户任务，监督任务继续运行。

独立汇编 ELF 和 `no_std` Rust ELF 都经过真实执行。程序检查入口参数、初始数据、BSS、栈和两次 GETPID 返回值，再以 23 退出；Rust panic 处理函数使用 EXIT(120)，验收只接受正常的 23，本轮没有单独触发 Rust panic 路径。Rust 用户工程单独构建、单独锁定依赖，并由迁移内核嵌入，不与内核程序直接链接为同一个入口。

正式目标运行在一次 QEMU 启动中预热后执行八轮，每轮包括：

|阶段|实际检查|
|---|---|
|ok|汇编程序执行系统调用、检查内存并退出 23|
|null-read|读取地址 0，仅故障任务退出 -11|
|text-write|写入代码入口 0x10000，核对写异常地址和退出 -11|
|stack-execute|在 0x7ffff0 执行栈内容，核对执行异常和退出 -11|
|kernel-read|访问实际已映射、U=0 的内核函数地址，核对读取异常和退出 -11|
|preempt|用户无 syscall/yield 忙等，内核观察任务通过定时抢占完成握手，用户恢复后退出 23|
|rust|实际 Rust 用户 ELF 执行相同 ABI 和内存检查|
|ok-after|异常及 Rust 程序之后再次启动成功程序|

包括预热，共 65 个用户任务：33 次正常退出、32 次预期页异常退出。另有 9 个短暂内核观察任务参与预热和抢占握手。每一正式阶段结束后，全局已分配页数均为 1168，实际已用堆均为 269090 字节，与预热后的基线精确相等；没有放宽误差。

截断 ELF 和入口落在数据段的 ELF 在启动任务前被拒绝，内部错误为 InvalidInput，前后资源不变。这是装载器验证，不是用户 exec 接口。实际初始用户参数只是探针协议，不声称完成 argc/argv。

原基础验证仍执行：命令解析、4096 字节分配校验和、两个内核线程结果 21/34。没有连接磁盘或网络。

## 发现并修正的问题

### 初始用户现场与内核 trap 区重叠

首版将 UspaceContext 作为进入函数的栈上局部变量。`enter_uspace` 又向该任务栈顶 trap 区写入内核 GP/TP，覆盖了重叠的用户寄存器槽。真实用户程序两次以 101 退出。GDB 在 `_start` 观察到 a0=`0xffffffc080229000`，而不是 PID；失败 ELF 的反汇编记录了 GP 写入和 a0 恢复的位置。

修复：初始现场改由任务扩展持有，内核栈仅承担底座 trap 保存区。使用无捕获入口进入 U 态，避免不返回路径留下拥有堆资源的闭包。SPP=User、SUM=0，并在系统调用边界核对这两个条件。

证据：`first-user-failure/`、`diagnostic-exit/`、`gdb-entry.log`、`gdb-command.json`、`entry-red-disassembly.log`；修正后的第一次实际通过在 `first-green/`。

### 外部任务强引用影响精确回收

固定上游 GC 遇到仍被 joiner 持有的任务时，会保留退出队列条目并等待下一次退出通知。首版监督者在 join 返回后立即释放句柄时可以通过，但插入一次明确的调度让出后，真实运行报 `user task GC did not complete: warmup`。

修复：退出状态与任务强引用分离。使用独立 Completion + WaitQueue，任务扩展析构时通知监督者；发布阶段在底座短保护区内释放外部任务强引用，只保留弱引用。监督者仍保留主动让出的调度刺激，确认自身已回到内核页表、用户与观察任务均结束后再释放映射。没有更改上游 GC 或关闭正常抢占。

证据：`gc-red/`、`gc-green/`。这是迁移接入对底座回收契约的修正，不是完成用户 waitpid。

### BSS 探针的文件布局

增加抢占握手数据后，首个链接布局把 `.gate` 放在 `.bss` 后，使 PT_LOAD 的文件长度覆盖 BSS。读取零值仍能通过，但不能证明文件长度之外的零初始化。

正式宿主回归实际编译 ELF，发现 `p_memsz - p_filesz = 0`，预期至少 16 字节。将 BSS 移到数据段尾部后，回归通过，实际目标系统重新运行通过。证据：`bss-red.log`、`bss-red-confirmed.{json,log}`、`host-final.{json,log}`、`eight-rounds-asm-green/`。首次 RED 的 shell 退出码包装发生转义错误，随后用 Python 子进程重新捕获，确认测试退出 1。

### Rust 链接脚本未被增量构建追踪

新 Rust 用户工程通过 RUSTFLAGS 指定链接脚本。正式回归先成功构建，再把独立临时副本的脚本改成无效内容；修复前第二次构建仍退出 0，沿用了旧 ELF。

修复：`rust-user/build.rs` 明确声明 `cargo:rerun-if-changed=linker.ld`。同一回归随后拒绝坏脚本，正常目标重建通过。证据：`linker-dependency-red.{json,log}`、`host-final-with-rust.{json,log}`。实验只修改临时副本，不污染工程中的链接脚本。

### 构建失败留下旧的通过状态

接入阶段的真实编译失败发生后，旧运行器会保留上次 `result.json` 的 passed 状态。命令本身退出失败，CI 不会因此成功，但人工读取结果文件可能误读旧证据。

修复：启动构建前先写入本次状态；构建失败记录 `build-failed`、实际退出码及 `qemu_started=false`，不再关联旧 ELF。旧串口原文保留，结果元数据明确它不是本次启动。正式回归验证没有启动 QEMU、错误继续向调用者传播、旧日志没有被删除。证据：`stale-result-red.{json,log}`、`host-delivery.{json,log}`。

## 抢占负例与验证边界

用户程序先写 request=1，再在用户态纯忙等，只有内核观察任务写入 response=2 后才能继续。正常运行验证握手、选定寄存器和内存内容。受控负例在独立 target 中，仅为该次实验清除 `sie.STIE`；实际停在第二次 GETPID 之后，30 秒超时退出 -9，验收器退出 1。源文件在 finally 中按字节恢复，并核对哈希。正式源码没有关闭定时器的路径。

最初的负例只清除初始 SPIE，目标运行仍通过，实验的「应超时」断言失败。此尝试不能作为有效 RED：RISC-V 在 U 态忽略 SIE，具体 S 级中断仍取决于 `sie` 对应位。随后依据[官方 Supervisor 规范](https://docs.riscv.org/reference/isa/priv/supervisor.html)改用 STIE 对照，得到有效预期失败。

两份结果分别保留在 `preemption-disabled-red/`（目录名沿用实验开始时命名，实际目标通过、实验预期失败）和 `preemption-no-stie-red/`（实际预期超时）；不挑选或删除不符合假设的尝试。

协议验收使用完整行、任务 PID、初始参数、异常地址、固定阶段及八轮边界关联事件。宿主负例覆盖每个关键事件缺失、重复、错误返回、错误权限/地址、资源不恢复、重复 PID、结果提前、跨轮搬移和 panic。旧基础日志不能满足新用户态条件，这属于新增验收要求，不是宣称原基础验收器有漏洞。

## 文件、命令和结果

主要代码为 `migration/arceos/src/userspace.rs`、`users/probe.S`、`users/linker.ld`、`rust-user/`；main.rs 接入检查，Cargo.toml/Cargo.lock 接入已有底座模块和最小依赖。build.rs/build.sh 构建并嵌入用户 ELF，env.sh 支持独立实验 target。check.py 与 test_userspace.py/test_check.py 维护新协议及构建回归。

操作说明见 [迁移 README](../../migration/arceos/README.md) 和[用户态说明](../../migration/arceos/USERSPACE.md)。本轮没有复制或修改上游 axcpu/ArceOS 源码。

|实际命令|结果|原始记录|
|---|---|---|
|`cargo +1.85.0 test --locked -p mini-abi -p learning-core`|54 项 Rust 测试通过|`host-0.log`、`host-checks.json`|
|`python3 -m unittest discover -s migration/arceos -p 'test_*.py' -v`|最终 11 项 Python 测试通过，含多个负例子检查|`host-delivery.log/json`|
|`cargo fmt --manifest-path migration/arceos/Cargo.toml -- --check`|通过|`fmt-app.log/json`|
|`cargo fmt --manifest-path migration/arceos/rust-user/Cargo.toml -- --check`|通过|`fmt-rust-user.log/json`|
|`make fmt`|通过|`host-3.log`、`host-checks.json`|
|`make docs`|通过|`docs.log/json`|
|`git diff --check`|通过|`diff-check.log/json`|
|`env CARGO_NET_OFFLINE=true python3 migration/arceos/check.py`|真实 QEMU，八轮，退出 0；最终结果关联当前源码|`target-final-record.log/json`、`final-runtime/`|

命令通过已有 WSL Ubuntu-C5-20.04 运行，目标构建 nice=19、CPU0、单构建任务。正常迁移 target、宿主 target、两种受控负例 target 独立，Rust 用户程序使用正常 target 下的 user 子目录。没有安装或升级共享工具。

编译期间另外修正了返回私有 AxTask 类型、opaque closure 借用生命周期两处接入错误，原输出分别在 `preempt-build-error/`、`preempt-lifetime-build-error/`。首次全量离线重建锁文件因本地缺 git tag 引用而失败，随后用现有锁文件解析增量依赖；没有因此升级上游依赖。辅助 WSL shell 转义失败不计作内核失败，后续命令以 Python 包装保存退出码。

最终源码清单、补丁、未跟踪源码 ZIP、原始运行材料及 ELF/用户 ELF 哈希见证据目录的 `final-integrity.json`、`final-source.zip`、`final.patch` 和 `final-runtime/`。用户 ELF 归档会核对其字节确实包含在本次内核 ELF 中，不以缓存文件名认定归属。

## 未完成的范围

没有运行旧 MiniOS 全部 42 场景、旧镜像升级或旧 Shell；本轮没有修改这些运行入口和磁盘接口，不能把既往结果算作新底座通过。没有远程 CI 或发布结论。

新底座还没有用户 fork/exec/waitpid、COW/按需堆、文件系统/fd/pipe/cwd、原 Shell、完整 argc/argv、浮点上下文或内核栈 guard。用户非法指令等非页异常仍可能走底座 panic 路径；当前页分配和任务分配的 OOM 回滚也没有目标验证，不能继承旧 MiniOS 的失败注入结论。下一轮应先补非页异常隔离及可恢复分配契约，再推进多进程生命周期。

手动磁盘仍受保护：mini-os-v04/build/fs.img 初始不存在；mini-os-learning/build/fs.img 初始 SHA256 为 `05e3470688980223d43a202ef893a7c06d26005d7b212945b6825c11676d465d`。结束时核对见 `final-integrity.json`。没有恢复定时任务，没有提交、推送、合并或改动标签。
