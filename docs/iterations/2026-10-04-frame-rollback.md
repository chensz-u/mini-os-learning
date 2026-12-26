# 2026-10-04 fork/exec Frame 分配失败与回滚验证

本轮仅验证选定程序配置的可控 Frame 失败，不扩展正常内核功能。原有生命周期、T17、T18 修改和报告保留，不提交或上传。以下记录实际执行结果、覆盖表和限制。

## 现场基线与证据

分支 feat/v04，HEAD `dcaa45bae62611e40967f2fd9b78bd622b2ab71d`。开始时10份tracked修改和7份未跟踪源码/记录；222份文件已冻结到`.local-evidence/frame-rollback-20261004/source/`，包含未跟踪源码。baseline.patch摘要`91c4462e20a7e6b0b2f424e3189105014c647c7d9a76539824cebf4ffc9ffd7b`。历史19场景results与整个logs先归档，不能作为本轮结果。

已读README、session_summary、上一轮整体验收、生命周期、T17/T18和io-error-audit；未发现额外AGENTS.md。设备I/O失败仍会panic，不在本轮范围。专用WSL Ubuntu-C5-20.04/root，独立target `/root/.cache/minios-frame-rollback-20261004-target`，nice19/CPU0/jobs1，不安装工具。

## 资源生命周期调查

| 路径/资源 | 临时归属与失败清理 | 原进程可见状态提交 |
| --- | --- | --- |
| syscall EXEC参数 | 255字节栈数组，用户地址验证后复制；格式失败直接返回 | 不修改任务 |
| exec程序读取 | read_program的临时Vec和Command；读入会预热块缓存 | 不替换fd/地址空间 |
| Memory::new根表 | 先try_reserve再申请Frame；root由tables持有 | 不发布任务 |
| map中间页表 | Frame申请后写入临时表并推入已保留容量的tables | 仅临时页表改变 |
| add_page用户页 | 局部Frame先持有；map失败局部Frame释放，成功转入pages | 仅临时Memory改变 |
| clone_eager | child拥有所有已完成复制页、表；失败返回释放child及局部Frame | 全部复制成功后fork才分配PID并登记Ready任务、复制Arc fd表 |
| from_elf | mem持有全部已建立页表、段页、四页栈；失败销毁整个临时mem | exec全部装载成功后才依次替换memory/context/name；fd和父子关系不替换 |
| exit/wait | exit释放Memory和fd引用，Zombie退出记录由wait收取 | 成功恢复子退出73、被测程序退出74，监督进程收取并核对基线 |

不能仅凭Drop认定正确：T19在根表、MMIO表、用户表、段页、栈页实际Frame调用序列中逐点触发，核对失败前后资源和可见状态。fork在复制失败时尚未消耗PID；本轮不要求PID回退。Vec/Arc全局OOM、参数/ELF畸形、设备错误不由Frame注入代表。

## 测试设计与实施顺序

采用独立T19磁盘场景和rollback_driver监督进程。rollback_small与rollback_large共用测试流程；后者保留并volatile访问三页BSS，提供不同地址空间。通过已有TASKINFO观察父进程Waiting，最多64次poll，最终QEMU运行超时360秒，不靠固定delay。

frame_audit仅在CASE=T19编译；1100控制号的10/11登记当前PID及下一次fork/exec窗口，12—16查询次数/触发/未解除状态/归属/操作。dispatch包装整个对应syscall（包括exec参数复制），结束无论成功失败均关闭窗口并清除point，成功exec的新程序接收报告。T16/T17的1—4语义不变，其他场景和shell无新控制。Frame计数包含尝试失败的那一次。

先预读固定两个ELF与固定abcdef文件，运行四个成功采样（含真实fork/exec/wait及权限、偏移检查），再建立稳定资源基线。每个失败位置返回ENOMEM且报告attempts=point+1/fired=1/active=0；精确比较Frame/actual heap/任务集合及父子关系，验证多个volatile内存标记、栈和后续syscall；只读fd3仍读到b、write=-9。随后无注入成功恢复：fork子修改自己内存、读c、退出73，父读d且原标记不变；exec的新程序从零初始化BSS进入check分支，读c、等待已有子进程读d退出73、再读e，保持权限和fd编号，最终退出74。

成功次数N先由真实操作测量并经退出状态回传监督进程；枚举0..N-1及N边界，最多256位置。正式默认完整枚举、重复2次；smoke仅0/1/2加成功边界、1次。每位置完整start→fail（失败位置）→recovery→end，带config/op/pass/point。监督每次回到单任务、精确Frame/heap基线，不能用fd编号复用代替资源证明。

正式小型合成回归在scripts/test_frame_rollback.py维护。先RED验证旧通用校验错误接受坏序列，再增加T19局部全行顺序校验；检查缺失/重复位置、跨位置结果、未触发、错误errno、资源漂移、缺失恢复、残留注入、提前完成和panic。timer等无关输出允许穿插。正常run/debug拒绝T19手动盘入口，build/注册/磁盘/Windows入口完整接入，shell清单排除三个测试程序。

计划：宿主基础设施→小规模smoke→全部位置一次→有限重复→T16/T17/T18→host/fmt/docs→冻结实现→完整当前20场景→正常shell排除→相关独立upgrade。遇无法解释失败先保留输出定位，不带失败扩大矩阵。

## 已完成矩阵与前置失败分类

| 配置 | ELF段页/栈页/页表Frame | fork成功尝试N | exec成功尝试N | 每遍失败位置 | 成功边界 |
| --- | --- | --- | --- | --- | --- |
| small | 8/4/5；BSS24字节一页 | 17 | 17 | 两操作分别0—16 | 两操作分别17 |
| large | 10/4/5；BSS12288字节三页 | 19 | 19 | 两操作分别0—18 | 两操作分别19 |

段权限/虚拟地址/文件长度/内存长度/ELF摘要见elf-layout.json；最后完整集合的ELF另存并重新生成最终布局。没有未触发的失败点，没有超过256上限或未覆盖的选定配置位置。成功边界N正常完成且attempts=N/fired=0/active=0，未将边界误报为失败。除此之外的程序配置不在结论范围。

实际步骤：verifier-red退出1，3个方法中10个失败证明旧通用验收未验证新T19协议；verifier-green和verifier-final退出0。entry-red在冻结的旧run.py上证明T19未被入口拒绝，entry-green通过当前正式用例；debug也覆盖T19。smoke（0/1/2及N、1遍）通过；第一次全部位置在120秒运行预算耗尽，末尾到large exec14的失败断言，没有panic或资源断言失败，退出2，作为运行器预算不足保存，不能计为通过。仅T19改为360秒有界预算后，qemu-enumeration-retry一遍全矩阵退出0（72个失败位置和4个边界）；qemu-repeat两遍全矩阵退出0（144次触发和8个边界），每项都有恢复链。

最初fmt-initial退出2，指出新增mod排序/长match和新增程序格式；只格式化本轮相关文件，format-new与fmt-final退出0。早期smoke/首个超时未留存单独ELF，不用它们代替最终冻结实现的矩阵证据；后续阶段记录源码清单、差异和ELF摘要，最终集合保留源码和ELF实体。

两遍运行监督基线均为tasks1/Frame14/actualheap75904；失败操作前后精确比较，成功fork子73/被测程序74均被wait收取，恢复后无Zombie残留。small fork操作前Frame31/heap146240；small exec保留活子时Frame48/heap216448；large exec对应Frame52/heap232832（以原始行实际值为准）。未重定义基线或放宽误差。

## 修改范围

新增os/src/frame_audit.rs与三个rollback用户程序、共用rollback_probe.rs、T19局部frame_acceptance.py和正式test_frame_rollback.py。mm.rs增加测试专用Frame观察点；syscall.rs在完整syscall边界关闭观察窗口；os/build.rs仅T19启用cfg。main/task仅注册T19、挂载及exec来源，没有改变fork/exec/exit/wait的正常资源/提交算法。build/test/run/Windows/cases/Makefile/README接入新场景，保留T16/T17旧控制、T18职责与原验收规则。

原始命令统一由`.local-evidence/frame-command.py`执行，入口为`wsl -d Ubuntu-C5-20.04 -u root -- env PATH=/root/.cargo/bin:/usr/bin:/bin nice -n 19 taskset -c 0 python3 .local-evidence/frame-command.py <证据名> <命令argv>`。commands.json含精确argv、UTC起止、退出码和实际env；smoke及1遍通过显式env参数，正式默认清除所有缩短轮数变量。对应.log/.exit为原始输出，qemu-*子目录为当次目标日志及results快照。Windows入口仅做参数接入与PowerShell语法检查，无新增共享target或工具。

## 最终冻结实现验收与交付

本轮未发现可复现的fork/exec Frame回滚内核缺陷，交付的是覆盖和测试基础设施。最终230份验证文件在运行前冻结到final-source/，逐文件清单摘要`1554aa5eb132f521ee7262f43f7d4feb16b22e0a39655e46c0ea130a5026a9fc`；累计差异final.patch摘要`5ca18344d7ba178b366c00444989c6cce7cd3b36c739dbd8ead2d1bd9dd8a94e`。本报告在完整运行后补充交付结果，交付文件摘要另记，不混淆冻结时的报告草稿和最终报告。209份不在本轮编辑范围的既有文件哈希保持一致，包括此前用户程序和迭代记录。

| 实际命令/阶段 | 退出码/结果 | 证据入口 |
| --- | --- | --- |
| python3 scripts/test_frame_rollback.py（RED→GREEN） | RED1/10个失败；GREEN0/3方法通过 | verifier-red、verifier-green、verifier-final.log/.exit |
| 冻结旧入口回归→当前正式入口回归 | RED1/T19未拒绝；GREEN0/13方法 | entry-red、entry-green.log/.exit |
| make test CASE=T19（smoke） | 0；3点及N，1遍 | qemu-smoke/T19.log |
| make test CASE=T19（首次完整） | 2；120秒timeout，未通过 | qemu-enumeration/T19.log |
| make test CASE=T19（完整重跑，1遍） | 0；72次失败及4个成功边界 | qemu-enumeration-retry/T19.log |
| make test CASE=T19（有限重复，2遍） | 0；144次失败及8个成功边界 | qemu-repeat/T19.log |
| make test CASE=T16/T17/T18 | 各0；真实QEMU通过 | qemu-regression-T16/T17/T18各自日志 |
| make host-test | 0；54 Rust、24 Python | gate-host-test.log/.exit |
| make fmt、make docs | 各0；22章/18实验/90文档/7 Mermaid | gate-fmt、gate-docs.log/.exit |
| 冻结后make test CASE=shell | 0；当前20/20完整通过 | qemu-full-suite.log/.exit、final-results.json |
| make build CASE=shell | 0；正常shell构建 | normal-shell.log/.exit、shell-check.json |
| make upgrade-test | 0；独立旧镜像六阶段更新/保留通过 | upgrade.log/.exit、upgrade-logs/ |

完整集合是T01—T19及P01，无缺项、重复项或旧结果补足。每项日志mtime晚于本轮完整启动，result-association.json记录各日志SHA256和时刻；final-results.json摘要`c62d7707417036169b274158a9ff5cfc2fe431e6e838f1556ba5ed584ddf389b`。T14实际默认1000轮、T18默认8轮、T19默认limit0/repeats2；最终T19再次验证144次注入、152条成功恢复链（包括8个无注入边界）。T02预期panic、T07持续运行观测仍按原规则，不以超时普遍通过。正常完整源和历史源码采用不同target，未重复L18、任意OOM或设备强停实验。

最终T19三个用户ELF及内核ELF保存于test-elf/，elf-layout-final.json记录映射和摘要。正常shell文件程序清单仍为19项，不含rollback_*、fd_lifecycle、fd_exec_check，嵌入APPS只有shell；CASE配置和nm确认frame_audit/test_hooks均未进入正常内核。最终build/kernel.elf仍是正常shell，摘要`79cd8da6d7447af3ba6a81e19ac46ec0984c16943d799b90a70e7c74d01a354b`；未在原手动盘启动、更新或调用私有控制。Windows脚本参数与语法通过，未额外启动Windows包装器。

共享build.py和fs-apps应用清单新增测试程序，并影响离线升级的同一路径，因此升级有实际关联：独立临时v0.3源码、old-target、upgrade.img，旧数据写入→新核读旧盘→更新19正常应用→新应用在旧核waitfallback→重启数据摘要不变→空note；测试程序未混入正常更新，其他文件保留。

final-integrity.json与delivery-verification.json证明验证期间冻结文件未变、HEAD及标签未变，主仓库手动build/fs.img仍为`05e3470688980223d43a202ef893a7c06d26005d7b212945b6825c11676d465d`，改进工作区未创建手动fs.img。源码快照/差异/未跟踪文件、日志、驱动和命令/退出码都有本地证据；evidence-manifest.json索引原始文件摘要，delivery-files.json记录最终文档和session摘要。

## 残余限制与停止

只覆盖两个选定ELF、当前单核实现及fork/exec窗口中的72个不同可触发Frame位置。没有全局Vec/Arc/buffer/设备分配失败矩阵、耗尽物理内存实验、并发多核注入、设备错误恢复或小时级压力结论。未强制触发64次父Waiting查询的超限分支；成功关系和恢复已真实验证，不能推断任意调度负载。没有直接OpenFile实例计数，fd语义、共享偏移、权限、精确heap回基线分别构成受控证据；不把其中一项视为全系统无泄漏证明。

本轮没有业务内核修复，没有未解释的失败；早期超时和格式失败保持原始记录且后续对应验证已通过。没有提交、推送、PR、发布、main合并、标签移动、共享工具升级、WSL重启或停止其他项目。必要矩阵和回归完成后停止，不继续扩展功能。
