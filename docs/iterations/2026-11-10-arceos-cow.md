# ArceOS COW 迁移与失败回滚（2026-11-10）

## 基线

工作区 `mini-os-arceos`，分支 `migrate/arceos-20261109`，HEAD `4758ebb38997ddb49a467ed3b4505db259b799b9`。本轮开始于 08:33:04 UTC。原有未提交迁移和上游补丁保留，本轮没有提交、上传、合并或移动标签。

证据目录 `.local-evidence/arceos-cow-2026-11-10`。`baseline-manifest.json`、源码 ZIP、差异及 `previous-runtime` 保存开始状态；基线清单与命令回执采用不同名称，不覆盖上一轮记录。基线已含本轮设计计划，产品源码修改发生在冻结之后。

## 实现

`memory.rs` 增加可失败共享页所有权、COW 克隆准备、父权限提交、逻辑权限查询、跨页写入准备和单引用恢复。物理分配仍来自 ArceOS；页表由各进程独立持有。

`process.rs` 在全部子任务准备成功后提交父写保护；wait/TASKINFO 使用可失败写回，wait 失败保留 Zombie 并恢复当前任务状态。`userspace.rs` 识别真实用户写缺页标志，分离 COW 恢复、ENOMEM 退出和原保护异常。

`cow.rs` 与 `users/cow.S` 提供内核所有权和真实用户组合检查。新用户探针接入构建及重建依赖。验收器与正式合成正反例同步；运行器增加显式 eager 对照，记录实际模式，不能用父环境伪造构建归属。接口和调用顺序见 [COW 说明](../../migration/arceos/COW.md)。

`rust-user/src/lib.rs` 提供本迁移入口的进程 ABI 封装，`rust-user/src/bin/cow_process.rs` 在同一个真实 Rust 用户进程中完成 64 次 fork、静态数据写入、栈检查、阻塞等待和收取。子进程通过有界 TaskInfo 查询确认父进程已 Blocked，不用固定延迟安排先后。构建入口跟踪并嵌入此 ELF，原 Rust 探针继续保留。

`cow_bench.rs` 比较 8 页和 256 页的完整复制、零写入 COW、单页写入和全页写入。验收器只断言实际复制页、资源关系和回收，不强求某种模式更快。收尾复核另补跨页后半段只读及地址溢出的拒绝断言；拒绝前后原映射、引用、字节和资源不变。这部分新增覆盖，没有发现需要另修的内核缺陷。

## 失败证据

1. `cow-red`：原 eager 在真实目标上得到不同数据物理页，违反共享断言。两数据页的克隆新增 5 页；COW 初步版本同用例新增 3 页。这是新能力的 RED，不是 eager 实现错误。
2. `cow-first`：使用了当前 memory_addr 不支持的泛型指针方法，构建失败，未算作目标失败。随后 `cow-first-target` 因遗漏用户缺页标志中的 USER 位，子进程写数据退出 -11；修正为 USER|WRITE 后原进程与 exec 阶段通过。
3. 分配矩阵整合初期的计数假设不准确。真实 profile 显示普通探针装载/任务准备为 12 页、13 字节分配点；COW fork 为 4 页、5 字节点，eager fork 为 12 页、13 字节点。保留两次因计数不符而失败的原始日志，没有把未触发的点算作通过。
4. `parent-negative`：受控版本只漏掉父页表写保护。父写入后污染子进程继承值，子退出 171、父退出 173，目标断言和验收拒绝。实验使用独立 target，`parent-negative-restoration.json` 证明源码逐字节恢复。它不是对已发布版本的故障声明。
5. 中间运行完成目标阶段后被旧验收协议拒绝的结果单独保存；只有协议接入后实际重新校验或重跑的结果才算通过。
6. `rust-negative`：同样漏掉父写保护，但直接运行 Rust 64 轮程序，避免先被汇编探针捕获。第一轮子进程和父进程均退出 181，`process program rust-cow-loop` 断言失败；恢复后的真实运行通过。两个受控实验均未进入交付源码。

## 已有目标证据

`cow-kernel-audit3` 完成 COW 内核事务和原进程/exec 集合；`cow-user-audit2` 完成用户写回与缺页失败组合；`eager-audit` 保留复制路径的完整失败矩阵。每次命令的精确 argv、UTC 和退出码由同名 `*-command.json` 记录；原始串口、ELF、bin 和源码输入哈希在对应 `*-runtime` 中。

固定三数据页对照中，eager 新增 6 页、144 字节实际堆，COW 新增 3 页、72 字节实际堆。这是该具体用例的创建后资源增量，不是全系统峰值、耗时优化比例或比赛性能结论。

COW 内存审计覆盖新子页表根/中间表、Frame 列表、跨两页拆分的两个物理页、准备列表及两项引用元数据失败；每项检查 ENOMEM、真实触发与清窗、原内容、PTE/引用及页/堆精确恢复，随后不重建原地址空间直接重试。

真实 wait 审计覆盖跨页写回的 2 页和 3 字节分配点。返回 ENOMEM 后，用户检查原四字节仍为 `55 66 77 88`，重试收取同一子 PID；另一个仍存活子进程确认其四字节未被父进程写回改变。用户缺页审计覆盖 1 页和 2 字节点，故障任务退出 -12，父进程恢复且后续真实操作成功。故障窗口只存在于审计构建，并绑定实际执行任务。

## 宿主环境观察

宿主测试曾在 Python 3.8 的 `re` / `sre_parse` / `enum` 内部出现不同异常，原始 `host-protocol`、`host-error-reproduce` 保留。普通命令的 `host-final-default` 曾通过 33 项；增加跨页拒绝负例后，`rejected-range-host` 为 32 项通过、1 项 error，异常发生在既有 exec 负例的 `sre_parse.SubPattern.__init__`。随后 `host-delivery-isolated` 使用 `python3 -I -X dev`，同一集合 33 项通过。

没有改测试断言、安装工具或修改系统 Python。单独 100000 次标准库正则实验未复现；`stdlib-investigation` 在普通解释器中脱离 unittest，完整检查同一批 1130 个缺失/重复 exec 日志，全部被正确拒绝。脚本保存解释器版本、源文件和字节码哈希，不能据此断定原问题消失。根因仍未定位，不能将本轮概括为“所有宿主运行均通过”。

证据检查器曾要求 `nm -C` 输出完整解码的 `cow::USER_FAILURE`，实际 LTO 符号带 `.0` 后缀而未解码；修正为同时能识别该原始符号的 `USER_FAILURE` 检查，普通构建仍要求不存在，审计构建要求存在。此为证据脚本的匹配修正，不是删除内核检查。直接执行 `make fmt` 首次因 WSL PATH 无 cargo 退出 2，改用已有 `migration/arceos/env.sh` 后通过，没有安装工具。

## 复现命令和证据组织

已有 WSL 的发行版为 `Ubuntu-C5-20.04`，固定 Rust `nightly-2025-05-20`；所有构建单任务、`nice -n 19`、CPU 0，未修改共享工具链。下列是工作区内的实际命令主体，外层由证据包装器保存 stdout/stderr、精确 argv、UTC 和退出码：

```sh
python3 -I -X dev -m unittest discover -s migration/arceos -p 'test_*.py'
env CARGO_NET_OFFLINE=true MINIOS_ARCEOS_TARGET=/root/.cache/minios-arceos/target-cow-current python3 migration/arceos/check.py --allocation-audit
env CARGO_NET_OFFLINE=true MINIOS_ARCEOS_TARGET=/root/.cache/minios-arceos/target-cow-eager python3 migration/arceos/check.py --allocation-audit --eager-fork
env CARGO_NET_OFFLINE=true MINIOS_ARCEOS_FEATURES=allocation-audit,eager-fork MINIOS_ARCEOS_TARGET=/root/.cache/minios-arceos/target-cow-normal python3 migration/arceos/check.py
bash migration/arceos/env.sh cargo fmt --manifest-path migration/arceos/Cargo.toml -- --check
bash migration/arceos/env.sh cargo fmt --manifest-path migration/arceos/rust-user/Cargo.toml -- --check
bash migration/arceos/env.sh make fmt
make docs
git diff --check
```

普通构建故意给父环境设置审计/eager 特性，入口应覆盖为空；最终记录的实际模式必须是 cow、allocation_audit=false。本轮不依赖系统 Python 或 Rust 升级。

`*-command.json` 是命令回执，`*-runtime/serial.log` 是目标串口原文，`result.json` 绑定内核 ELF/bin、固件和源码输入哈希。`*-final` 为跨页拒绝覆盖前的中间成功，`audit-delivery` 为新增覆盖但格式整理前的成功；最终使用 `*-frozen-runtime`，不覆盖前述历史证据。

## 剩余范围

没有运行旧 MiniOS 全场景、旧磁盘升级、比赛测试、真实板卡或远程 CI。未实现懒堆、磁盘/文件层、原 Shell、多核或全局 OOM 恢复。所有 QEMU 均未附盘；手动盘结束哈希与源码/产物清单在最终证据中核对。

## 最终交付验证

以下三次运行使用最终格式化后的内核、用户程序和验收器；`frozen-inspection.json` 已逐项核对源码输入与当前工作区一致。任务数包含重复轮次，不是独立应用数量。

|记录|命令开始—结束 UTC|实际 fork 模式|用户任务数|exec 提交/失败回滚|结果|
|---|---|---|---:|---:|---|
|audit-frozen|09:43:09—09:43:38|COW|630|137/24|退出 0|
|eager-frozen|09:44:43—09:45:20|eager|617|137/24|退出 0|
|normal-frozen|09:46:10—09:46:34|COW|495|113/0|退出 0|

COW 审计另有 9 项内存克隆/跨页写回失败与 8 项真实用户 wait/缺页失败，均确认实际触发、窗口清除及成功恢复。eager 对照仍执行独立 COW 内存 API 检查，但不运行依赖真实 COW 写缺页的 8 项用户注入。三种模式都运行 Rust 64 轮程序、八轮生命周期及原用户隔离/抢占检查。最后保留的是普通默认 COW 构建。

最终普通 ELF SHA256 为 `65f20f76a648ec3ce3884ee6d0ee033a031084400d29f411a71df04545b1b560`；审计为 `5972d214b2ac676a0768081cda720dad8d5d3af71ed878d0d771f4a7c08cfc2a`；eager 审计为 `e30c46feec7ba4959ef298a772d4b7a619d53fc3a36dee8b3dc4a54af6d99e9e`。对应 bin、原始串口和固件哈希在各运行的 `result.json`。

普通构建生成 34 个用户 ELF，实际嵌入 29 个；5 个分配失败专用程序未嵌入。普通符号及字符串检查没有分配注入控制，审计符号确实存在。该集合是迁移验证程序，不是原正常 Shell 应用清单。

256 数据页的目标结果如下；“新增页”包含 3 个私有页表页，“实际堆”只计操作完成后的占用。

|操作|实际复制数据页|新增页|新增实际堆字节|
|---|---:|---:|---:|
|eager 创建|256|259|12288|
|COW 创建、不写|0|3|6144|
|COW 写 1 页后|1|4|6168|
|COW 写全部页后|256|259|12288|

每种操作释放后精确恢复原页/堆基线。计时原文全部保留；小规模和首次调用存在明显波动，全页写入也需承担拆分成本，因此没有宣称固定加速倍数。这里没有测瞬时分配峰值、真实硬件或多核性能。

迁移内核和 Rust 用户程序格式检查通过，旧入口 `make fmt` 经已有环境脚本通过；`make docs` 检查 126 篇文档、本地链接和 9 个 Mermaid 块通过，主仓库与上游 `git diff --check` 通过。最终宿主集合在隔离/开发模式下 33 项通过；普通模式的偶发标准库异常仍按上文记录为未解决。格式以外没有重跑旧 MiniOS 宿主 Rust 集合或磁盘升级，因为旧内核、文件系统和升级路径未改。

手动盘结束核对：`mini-os-v04/build/fs.img` 仍不存在；`mini-os-learning/build/fs.img` 仍为 `05e3470688980223d43a202ef893a7c06d26005d7b212945b6825c11676d465d`。固定上游 11 路径补丁与本轮基线逐字节一致。源码冻结、差异哈希、全部命令回执和本轮改动路径见证据目录的 `final-manifest.json`、`final-integrity.json` 与 `commands-summary.json`。
