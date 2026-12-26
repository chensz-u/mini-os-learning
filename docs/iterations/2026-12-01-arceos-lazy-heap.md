# ArceOS 用户按需堆与分配失败恢复

工作区为 `mini-os-arceos`，分支 `migrate/arceos-20261109`，起始提交 `4758ebb38997ddb49a467ed3b4505db259b799b9`。迁移源码含已有未提交文件。命令、退出码、串口日志、构建清单及源码快照在 `.local-evidence/lazy-heap-2026-12-01/`。每个命令的时间均使用 UTC。

## 从失败到实现

原 ArceOS 迁移入口无法执行 BRK。Rust 用户程序查询初始 break 后以 182 退出，监督进程因此中止。原始运行见 `brk-red-ended-runtime/serial.log`。同名较短的 `brk-red-runtime` 在进程结束前复制，只保留为操作记录。

新增的进程堆支持预留、缺页物化、缩堆、fork 继承、exec 成功重置以及失败保留。用户查询和调整分别遵循原 MiniOS 的 BRK/sbrk 约定。关键实现位于 `migration/arceos/src/memory/heap.rs`，设计与复现入口见 [HEAP.md](../../migration/arceos/HEAP.md)。

| 检查 | 观察 | 原始证据 |
| --- | --- | --- |
| 连续物化 64 页 | 最初每次首次访问相邻页都会替换页表根。改为在已有末级表中直接装页后，后 63 页共增加 63 个物理页且沿用原根。 | `neighbor-red-runtime`、`neighbor-green-runtime` |
| 跨两个 Sv39 分支写入 6 字节 | 两个缺页，以及一个共享页加一个缺页，各有 7 个页分配点和 3 个元数据分配点。逐项失败时根、原内容、引用、页数和实际堆恢复，同空间重试读回 abcdef。 | `heap-audit-full-runtime` |
| 单个相邻缺页 | 1 个物理页分配和 2 个字节分配点分别失败并重试。 | `heap-audit-full-runtime` |
| 实际用户指令与阻塞等待 | 收缩后读、执行堆页和越界读均以 -11 结束对应子任务。用户页分配不足以 -12 结束子任务。wait 写回分配不足保留退出记录，同 PID 重试成功。 | `heap-user-audit-runtime`、`recheck-heap-user-audit-command.json` |
| 两个固定种子的用户态读写 | 种子 1831565813 和 3663131626 的子任务分别返回 94562、84317。宿主独立重放并逐轮核对回收。 | `model-smoke-runtime` |

`heap-audit-profile`、`heap-user-permissions` 与 `heap-user-audit` 的旧宿主协议拒绝新增串口行。原始日志和失败退出码均保留；修订验收器后的重放有单独记录。

## 末页、空区间和 VMSTAT

- eager fork 对已经物化的堆末页执行整页逻辑写入。如果 break 只覆盖末页的第一个字节，这个内部复制被误拒绝，用户程序以 186 退出。改为直接复制物理后备页，保留系统调用的字节级边界。真实 eager 子进程验证末字节、独立改写和回收。见 `tail-eager-red-runtime` 和 `tail-empty-green-runtime`。
- 安全 Rust 调用 `taskinfo(&mut [])` 曾返回 EFAULT，目标程序以 187 退出。空切片可以携带一个对齐的低地址，零字节复制无需查页。现在对空区间只检查用户地址上界。另有已映射堆末页上的非空越界写回，确认返回 EFAULT 且首字节未改。见 `empty-slice-red-runtime` 和同一 eager 通过记录。
- 缩堆删除一个分支中的全部叶项后，原实现依据驻留页猜测末级表是否存在，再次扩堆会更换页表根。现在每个用户空间记录已经安装的末级分支，实测再次物化仅增加一个数据页。见 `empty-branch-red-runtime` 与 `empty-branch-green-runtime`。
- 原迁移入口未实现 VMSTAT，用户程序以 188 退出。现有 V1 的 184 字节布局、编号 1005 和版本 1 均沿用旧 ABI。数据页随所有权计数，私有建表在单核禁抢占区只测量建表调用新增的页，候选树销毁时回收。64 页夹具同时测量 VMSTAT 与 ArceOS 页分配器的差值。原始查询缺失见 `vmstat-red-runtime`，首次 COW 通过见 `vmstat-cow-runtime`。
- 实际 VMSTAT 跨页写回在第三次字节分配遇到 ENOMEM。同一父进程同址重试，读回版本 1、break 0x501000、堆驻留与累计物化各 4 页。审计首次被旧的 30 秒墙钟上限终止；同一二进制完整重启耗时 34.612 秒，收到完整日志并通过验收。审计启动上限改为 60 秒，普通单轮仍为 30 秒。原始证据见 `vmstat-audit-runtime` 和 `vmstat-audit-reboot-serial.log`。

## 构建条件与重放

本轮使用现有 WSL 发行版 `Ubuntu-C5-20.04`、固定的 nightly-2025-05-20 与 ArceOS v0.2.0 源码。QEMU 使用 RV64 virt、一个 hart、128 MiB RAM 和固定 OpenSBI。构建设置 `CARGO_NET_OFFLINE=true`、单 Cargo 作业；Linux 进程用 `nice -n 19 taskset -c 0` 启动。三种配置使用独立的 `MINIOS_ARCEOS_TARGET`，目录后缀分别为 cow、audit 和 eager。以下命令从项目根目录执行。

```sh
python3 migration/arceos/check.py
python3 migration/arceos/check.py --allocation-audit
python3 migration/arceos/check.py --allocation-audit --eager-fork
python3 migration/arceos/check.py --heap-rounds 8192
```

每次运行生成 `build/arceos/result.json`，包含启动参数、内核 ELF、加载二进制、固件、串口日志及输入文件的哈希。上一个结果在下次构建前归档。切换模式须重新构建，重放历史日志应使用产生它的协议版本。普通迁移入口使用内置 ELF，不接旧系统磁盘。旧版 heapdemo、cowdemo 和 vmstat 命令的完整运行还依赖普通用户程序装载与控制台 WRITE。

## 宿主解释器诊断

WSL 的 Python 3.8.10 在既有 exec 和用户态负例中曾从标准库 `sre_parse.SubPattern.__init__` 抛出 TypeError。此次从项目中独立出只导入标准库的复现，在 `python3 -I -S` 下于索引 21713 再现。异常指向字节码 `COMPARE_OP 8 (is)`，报错却为两个 None 不能比较大小。同一复现由已安装的 Windows Python 3.10.20 完成 200000 次匹配。详见 `host-model.log`、`stdlib-replay.log`、`stdlib-windows310.log`。这将故障范围缩小到了宿主解释器或其执行环境，具体成因尚待确认。

## 接近物理内存耗尽时的内核故障

固定平台 crate `axplat-riscv64-qemu-virt 0.1.0` 将可报告 RAM 的起点从 `0x80000000` 移到 `0x80200000` 以避开 OpenSBI，却沿用了原来的 128 MiB 长度，向分配器多报告了 512 个 4 KiB 页。QEMU 自身的 `info mtree` 显示 RAM 的最后一个字节是 `0x87ffffff`。当实际占用接近上限，内核清零物理地址 `0x881fc000` 对应的直接映射，触发了 S 态 StoreFault。故障 PC `0xffffffc0802340ba` 在当次 ELF 中对应 `memset` 的 `sd a5,0(a4)`。

采用固定版本的平台源码，以配置中的 RAM 终点减去固件后的起点，得到可报告长度 126 MiB。ArceOS 再扣除内核等占用。平台 crate 的其他构建文件与上游发布包按字节比对，范围计算是唯一的运行代码改动。构建入口通过当前迁移项目的 Cargo 补丁选择本地副本。[平台来源与许可](../../migration/arceos/vendor/axplat-riscv64-qemu-virt/UPSTREAM.md)

| 同一压力实验 | 结果 | 原始证据 |
| --- | --- | --- |
| 修复前，真实分配物理页 | 内核 StoreFault，验收命令退出 1 | `vm-final-audit-runtime/serial.log`、`red-instruction.log` |
| 修复后，COW 进程配置 | 占用 30,692 页，保留 4 页。写入返回 ENOMEM，仍剩 4 页，释放压力后同址重试读回 abcdef | `ram-fixed-audit-runtime/serial.log` |
| 修复后，eager 进程配置 | 占用 30,702 页，同一混合共享页夹具完成回滚与重试；用户进程按 eager fork 运行 1,024 轮 | `ram-fixed-eager-runtime/serial.log` |
| QEMU 独立视图与依赖来源 | 在 CPU 暂停时读取板级地址图；核对原 crate 包、提交及本地修改文件 | `qemu-map-checked.log`、`platform-origin.json` |

压力实验使用受控的页分配和测试地址空间，没有启用失败注入。另有 20 个跨页分配失败位置、3 个相邻单页失败位置，以及用户缺页、wait、VMSTAT 三条用户执行路径。两组实验分别检验真实物理余量和确定的事务中断点。字节堆仍有充足余量，整机字节分配器耗尽、其他板型及多核并发尚未验证。

## 宿主验证

迁移目录的 37 个 Python 用例全部实际执行，32 个通用用例在 Windows Python 3.10 上通过，5 个依赖 Linux 工具的用例在 WSL 通过，无跳过。详见 `host-portable-final.log` 和 `host-wsl-final.log`。共享 ABI 和 ELF 解析相关的 54 个 Rust 用例在隔离目标目录通过，命令见 `host-abi-elf-isolated-command.json`。根 workspace 的一次离线 Cargo 解析被旧文件系统依赖的缺失缓存阻断，保留 `host-abi-elf.log`。隔离测试使用同一份包源码；此次没有执行旧内核全部场景。


## 平台修复后的目标运行

以下四次启动均在修正物理内存边界后执行，每次 QEMU、宿主验收命令都返回 0。每行归档目录为运行名加 `-runtime`，含 ELF、加载二进制、固件、串口原文和 `result.json`。表中页数和字节数是每轮进程结束后的分配器读数，包含存活的监督进程及内核常驻开销。

| 运行名 | 模式 | 轮数 | UTC 起止 | 稳定页数 / 堆字节 | ELF SHA256 前 16 位 |
| --- | --- | ---: | --- | --- | --- |
| `ram-fixed-audit` | cow 审计 | 1 | 11:50:37—11:51:04 | 1167 / 269,154 | `27134e3a8216ac01` |
| `ram-fixed-eager` | eager 审计 | 1,024 | 11:53:51—11:55:39 | 1167 / 269,154 | `fb5c2f38ad997eb6` |
| `ram-fixed-normal-soak` | cow 普通 | 8,192 | 11:56:05—12:07:00 | 1167 / 269,154 | `f7546a0f8afcd1ce` |
| `ram-fixed-normal` | cow 普通 | 1 | 12:07:08—12:07:32 | 1167 / 269,154 | `8a99d1b3eeb5b7b4` |

普通 COW 的 8,192 轮中，父子各执行 512 次模型操作，共 8,388,608 步。每轮都检查目标 PID、阻塞、退出状态、回收后的空槽和资源读数。修复平台前，COW 和 eager 审计版也分别完成过 8,192 轮，同一组种子和子进程退出值的 SHA256 为 `1a16d339f81d96d6f7856712f9bc4bdda175c11d19e44f1dbc2117856f6a2afa`。这两次运行分别归档在 `vm-freeze-audit-runtime` 和 `vm-final-eager-runtime`，构建早于真实内存压力修复。

最终保留单轮普通 COW ELF，完整 SHA256 为 `8a99d1b3eeb5b7b40dd9ac868b9653c78292465d54403c2f7007fc9118f764b3`。构建产生 40 个用户 ELF，其中 33 个可逐字节在默认内核中定位，另外 7 个为分配失败专用。已用审计内核作对照核对默认 ELF 的控制符号与诊断字符串，逐个用户文件的装载段权限及哈希见 `frozen-inspection.json`。

各次源码、ELF、加载二进制、OpenSBI 和串口摘要分别核对。平台导入行随后做过 rustfmt 换行；受影响的运行保存了格式调整前的源码，并核对了运行代码。默认单轮交付构建与最终源码逐项相符。旧系统手动盘的 SHA256 为 `05e3470688980223d43a202ef893a7c06d26005d7b212945b6825c11676d465d`，另一个工作区的手动盘仍不存在。最终原始文件、批次差异和证据入口见 `final-integrity.json` 与 `evidence-index.json`。

用同一版 objcopy 从故障 ELF 与上述四个通过的 ELF 重新生成加载文件，五份均与各自 QEMU 实际使用的二进制逐字节相同。故障镜像偏移 0x340ba 处的字节为 1c e3，对应已定位的存储指令。见 `loader-bindings.json`。

格式检查涵盖原工程、迁移内核、独立 Rust 用户包及修过的平台文件。`make docs` 检查了 22 课、19 个实验和 127 份文档。`git diff --check HEAD` 通过，另将迁移目录中尚未跟踪的源码与开始时的快照比对，纳入本轮空白检查。命令和原始结果见 `fmt-final-repo`、`fmt-final-kernel`、`fmt-user`、`fmt-platform-green`、`docs-final`、`diff-check-final` 和 `working-tree-whitespace-final` 的日志。
