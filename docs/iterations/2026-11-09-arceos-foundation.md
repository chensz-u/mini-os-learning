# 2026-11-09：直接基于 ArceOS 的迁移基础

## 本轮结果

独立分支 `migrate/arceos-20261109`，工作区 mini-os-arceos，MiniOS 基线 `4758ebb38997ddb49a467ed3b4505db259b799b9`。ArceOS 是实际链接、初始化和调度底座，不是仅参考模块命名。固定官方 v0.2.0 的 `7e52baa8bed7a9dbfc59acfb9e07d3f71551d651`，子模块源码未改。

2026-11-09 15:17:20—15:17:21 UTC，真实 RISC-V QEMU 启动并退出0。迁移入口实际验证：

- 复用 learning-core 的引号/空参数解析及 i64::MIN 解析，复用 mini-abi 的 EINVAL=-22。
- ArceOS 分配4096字节，数据校验和505160，释放该Vec。
- 两个 ArceOS 内核线程分别返回21、34；其中一个休眠20ms，主线程join得到总和55。
- 分阶段记录完整且有序，无panic；没有连接磁盘或启用网络。

这不是完整系统迁移，也不证明精确堆回收、并发压力或用户进程语义。用户 ELF、syscall、fork/exec/wait、COW、lazy heap、easy-fs、fd/pipe/cwd和原Shell均尚未接入新底座。

## 文件和设计

`migration/arceos/Cargo.toml`、Cargo.lock和src/main.rs定义首个目标程序；直接依赖固定ArceOS与现有learning-core/mini-abi。setup.sh/env.sh/build.sh隔离工具链、固定工具版本、使用单任务低优先级及锁文件构建。check.py执行构建、30秒有界QEMU及严格结果验收，保存启动命令、源码/ELF/固件和日志哈希。test_check.py包含5项宿主测试，其中负例覆盖缺失、重复、乱序、错误结果、panic、退出错误；另外覆盖空工具缓存拒绝自动安装、固件损坏拒绝写入和已验证固件缓存复用。

.gitmodules固定上游来源；README、THIRD_PARTY和[迁移计划](../plans/2026-11-09-arceos-migration.md)分别说明入口、许可及接口差异。旧MiniOS默认入口暂时保留，未将其已有能力冒认为新底座能力。

## 实际失败与修正

1. 官方Rust下载缓慢。下载镜像站相同归档并逐项核对官方Rust manifest中的SHA256后，继续独立工具链安装。两次仅终止本轮自己的下载器，退出15记为主动中断；没有停止其他项目。
2. 上游make会自动安装未锁定依赖的cargo-binutils。首次构建在该步骤主动终止，记录退出-15；新入口预先验证工具版本，setup明确使用--locked安装。空缓存回归验证构建阶段不会自动安装。
3. cargo-axplat0.1.0不支持上游make使用的-C参数，构建退出2。固定0.2.0，使用其已核对的--manifest-path接口提前取得PLAT_CONFIG；不修改上游源码。
4. 当前QEMU没有默认RISC-V固件，启动退出1。改为显式固件。
5. 旧OpenSBI0.9缺少ArceOS所用DBCN接口，首次输出循环无法推进，30秒超时退出-9。GDB定位到axlog输出调用SBI，源码console_write返回值未推进对应这一兼容问题。旧MiniOS固件未改。
6. 官方OpenSBI1.6能执行全部目标检查，但默认配置移除了当前QEMU4.2.1需要的SiFive test关机驱动，最终关机超时-9。没有把完成标记当作通过。
7. 固定官方OpenSBI1.3：源码同时具备DBCN及CONFIG_FDT_RESET_SIFIVE_TEST。实际重跑正常退出0。固件下载到忽略的build目录，固定归档及二进制SHA256，未把二进制加入源码；旧固件仍保留。

这几项属于新底座工具/固件兼容性收尾，没有修改MiniOS进程、COW或文件系统机制。未升级系统QEMU或共享Rust环境。

## 命令与原始证据

证据目录 `.local-evidence/arceos-migration-2026-11-09/`，最终运行原件在build/arceos，并复制到证据final-runtime。

|检查|结果与证据|
|---|---|
|独立nightly-2025-05-20安装|成功；toolchain-final.log；官方manifest和镜像下载SHA记录保留|
|axconfig-gen0.2.0、cargo-axplat0.2.0、cargo-binutils0.4.0固定安装|成功；tools.log、axplat-compatible.log、binutils-locked.log|
|`python3 migration/arceos/check.py`，最终固件|退出0；compatible-firmware-boot.log、final-runtime/{build.log,serial.log,result.json,build-result.json}|
|`python3 migration/arceos/test_check.py`|退出0，5项；host-final.log|
|`cargo fmt --manifest-path migration/arceos/Cargo.toml -- --check`|见final-checks.log和final-checks.json|
|`python3 scripts/check_docs.py`、`git diff --check`|见final-checks.log和final-checks.json|

正式运行使用nice19、CPU0、单构建任务；独立RUSTUP_HOME/CARGO_HOME/target位于/root/.cache/minios-arceos。旧系统100Rust/86Python、T16 eager及普通COWShell结果属于mini-os-next的独立覆盖批次，详见该工作区2026-11-09-exec-invalid记录，不作为此迁移内核的验证结果。

失败原件分目录保留：unlocked-attempt、cli-incompatible、missing-firmware、boot-timeout、legacy-firmware-timeout、no-reset-device；debug-registers.log保存GDB观察，debug-gdb-no-elf.log是第一次未指定ELF导致GDB识别失败的记录。共4次正式QEMU命令尝试：缺固件退出1、旧固件超时、新固件无关机超时、兼容固件通过；另有2次短暂诊断启动主动停止，不能计入通过。

最终ELF SHA256：`f6d319bd4f2cb9492d03c4f022c55191a491f7da484ec624052c418a7d87cc49`。
最终bin SHA256：`5cdd3714d83163323cfb8c4dadd0b80e8d1cd52d5706d891b69612ee77eda97b`。
固件SHA256：`6d4d2eacb5b98a15027fae578d84358dcc4505f1c2cb9411aa97a711147ce719`。

## 未完成与保护边界

下一阶段是单用户ELF的GETPID/EXIT闭环、任务私有内核栈和页表切换，再处理故障任务隔离，随后才能承接fork/exec/wait和COW。ArceOS当前UspaceContext设置SUM，与旧MiniOS保护模型不同，需要明确设计和真实负例，不能直接沿用旧内核保护测试结论。文件系统迁移前不得把原easy-fs镜像交给默认axfs。

没有运行迁移版全场景或旧镜像升级，没有连接手动磁盘。mini-os-v04/build/fs.img仍不存在，mini-os-learning/build/fs.img仍为05e3470688980223d43a202ef893a7c06d26005d7b212945b6825c11676d465d。改动保留本地，未提交、推送或新建PR；定时任务未恢复。PR8不属于本批，未擅自合并。

收尾检查另发现Windows与WSL对上游子模块CRLF的Git判定不同：忽略行尾差异时diff退出0，子模块本地core.autocrlf统一后精确Git检查退出0。没有修改上游源码内容；首次检查退出1保存在final-checks-initial.log/json，后续结果见final-checks.log/json。
