# 2026-10-04 v0.5 内存边界修复与失败路径收尾

本轮范围是 sbrk 零目标歧义、非空中间页表 undo、SharedFrame 引用元数据失败。本地 feat/v04、HEAD dcaa45bae62611e40967f2fd9b78bd622b2ab71d。起始246文件与上一轮交付清单逐项一致；差异基线 a0af21c07d158b351d889c12f440a0a80edd6606d17a2ad2f2a5a7ded2851847。此前修改、未跟踪源码、历史记录和日志均保留。独立证据在 .local-evidence/vm-boundary-fixes-2026-10-04，初始 source/、source-manifest.json、baseline.patch、historical-* 留存。

专用 WSL Ubuntu-C5-20.04/root、nice19/CPU0、单任务，当前独立 target=/root/.cache/minios-vm-boundary-2026-10-04-target。没有安装升级、重启WSL或操作其他项目。正式运行清除 MINI_OS_ROUNDS/FD_ROUNDS/FRAME_LIMIT/FRAME_REPEATS，保持默认1000/8/0/2。所有磁盘实验走测试运行器创建的独立镜像，主仓库原手动镜像不触碰。

## 已复现并修复：sbrk

qemu-sbrk-red 是真实目标失败：old=94208 时 sbrk(-old) 返回94208，break仍94208，断言应返回-22而失败，用户任务退出101、make退出2。根因是 next=0被BRK当作查询，用户封装又将任意非负结果视为成功。

仅修改 user/src/lib.rs 的封装：next=0返回EINVAL；调整请求非负结果必须恰等于next才能返回old。checked_add/sub和负errno传递保持。BRK=214、brk(0)查询、内核合法调整及成功返回约定均未改动。

T20真实回归验证初始及扩2页后零目标都返回-22，break不变；sbrk(0)、合法负一页、缩至heap_base、低于heap_base、MIN/MAX请求及直接brk(0)均检查。当前有效break限于8MiB用户空间，MAX走范围拒绝、MIN走checked_sub失败；未构造不可达的usize高地址来声称覆盖任意未来地址模型。qemu-sbrk-green退出0，最终T20由新增完整字段验收检查两个零目标记录及收尾断言。

## 新增覆盖：非空undo撤销

user/src/vm_boundary.rs仅由T21 vmfail编译引用。先经测试查询30沿实际PTE确认0x400000-3及其第二页各缺一层末级表，不能靠固定地址推定缺失。另一个同布局子进程实测成功READ需要4次Frame/2次共享元数据分配，安装2张表；真实成功测量后退出，其表不带入待测子地址空间。失败点取实测次数减1，实际为3。

失败访问在两个数据页已暂存、第一张表已安装后，下一张表分配失败；测试计数明确installed=1、undone=1、fired=1、窗口active=0。失败前后两分支仍缺失，9项资源/状态精确一致。随后同一地址空间直接重试得到abcdef，安装2张表，分支查询均0；再次重新open读取同一缓冲区，Frame和表安装计数均0，现存映射不重复创建。原文件偏移通过第一次失败后仍读到abcdef证明未消费。

os/src/mm/access.rs只加入cfg(frame_audit)的PTE查询和安装/撤销计数，原撤销算法未修复或改写。该路径新增真实覆盖，未发现内核撤销缺陷。

## 新增覆盖：SharedFrame元数据失败

os/src/frame_audit.rs增加当前任务/下一内存syscall窗口的20控制，以及21元数据尝试、23安装、24撤销、30缺表查询。Frame注入与元数据注入互斥，单次fired；所有计数在arm时重置，成功/失败finish清窗。SharedFrame::new先真正取得Frame，再仅在测试构建模拟alloc返回null，与真实NonNull失败走同一Err/局部Frame Drop分支；没有提前发布SharedInner或增加数据计数。它不是全局分配器故障模拟。

T21依次覆盖meta-lazy、meta-cow、meta-lazy-cross、meta-cow-cross。单页point0实测Frame/meta各1；跨页point1实测各2，证明第一项成功准备后第二项引用元数据失败。cow由仍存活且Waiting的父进程持有原页，lazy从未物化预约开始。每次ENOMEM/fired1/active0，九项状态精确比较，随后同一READ成功得到a或abcdef，并核对原父进程的已知页内容。文件偏移未提前消费，最后正常退出62。没有改动SharedFrame引用释放算法或COW/lazy事务逻辑，未发现元数据失败资源回收缺陷。

还补齐测试窗口生命周期：目标任务arm后直接exit63，未执行匹配操作；退出钩子取消其未消费窗口，监督进程能注册下一个窗口并成功执行syscall。这个补齐仅属于cfg(frame_audit)测试控制，避免测试窗口污染；不将它描述成普通内核进程生命周期缺陷。

## 验收、修改范围和限制

资源日志字段顺序为(Frame,实际堆,data,table,resident,shared,cow,break,heap_resident)。失败前后所有9值必须完全相同，Frame还必须等于data+table。验收器逐行关联成功测量→阶段开始→数字资源比较→真实触发/撤销→成功重试，各metadata阶段按固定顺序执行。缺少、重复、乱序、fired0、安装/undo缺失、资源变化或成功重试缺失均拒绝，允许timer等无关输出穿插。T17/T18原验收逻辑及旧T21检查保留。

修改文件：user/src/lib.rs修复sbrk；vmcheck.rs真实边界回归；新增user/src/vm_boundary.rs、vmfail调用它；mm.rs共用null失败分支的窄注入；mm/access.rs仅测试PTE查询/撤销统计；frame_audit.rs仅测试窗口与计数；task.rs仅测试退出取消；scripts/vm_acceptance.py、test.py、test_vm_acceptance.py加强T20/T21及6个协议负例。不新增场景号、不改ABI结构/调用号、fork策略、程序清单或磁盘构建入口。

初始coverage-red由于尚未提供窄查询返回-22而失败，不能称内核回滚失败；coverage-first和protocol-green是真实目标通过。验收负例verifier-red出现6个assertRaises失败（旧验收器错误接受无效新协议），verifier-green三方法通过。初期RED独立ELF未归档，保留源哈希、差异、原始日志及退出码；不编造其原始内核摘要。最终完整和普通Shell内核独立归档并保存实际hash。

本轮元数据注入只测syscall READ路径。没有逐点覆盖任意Vec/Arc/全局分配器、设备I/O、元数据用户缺页OOM、每个可能的多级表分支或多核竞态；原T21用户Frame缺页OOM保留。当前用户空间只有根下一个低地址L1范围，覆盖的是两个末级分支、一个非空undo撤销。未改变Bare内核保护、部分堆页硬件粒度或空表/Vec保留到Drop的限制。

## 本轮实际执行与交付

commands.json记录实际argv、UTC起止、环境、退出码；每条命令有同名.log/.exit与执行前-source.json/-diff.patch。启动前缀为 `wsl -d Ubuntu-C5-20.04 -u root -- env PATH=/root/.cargo/bin:/usr/bin:/bin nice -n 19 taskset -c 0 python3 .local-evidence/boundary-command.py <证据名> <命令>`。

|证据名/命令|退出码/结论|
|---|---|
|qemu-sbrk-red / make test CASE=T20|2，真实用户态sbrk错误成功及USER PANIC，预期RED|
|qemu-sbrk-green / make test CASE=T20|0，修复后边界与原功能通过|
|qemu-coverage-red / make test CASE=T21|2，缺少新测试查询的预期失败，非撤销缺陷|
|qemu-coverage-first / make test CASE=T21|0，窄控制及失败路径真实通过|
|verifier-red / python3 scripts/test_vm_acceptance.py|1，六个负例被旧校验错误接受|
|verifier-green / python3 scripts/test_vm_acceptance.py|0，新协议三方法通过|
|qemu-protocol-green / make test CASE=T21|0，真实数字资源日志及强化验收通过|
|host-checks / make host-test fmt docs|0，54 Rust、27 Python、格式及文档通过|
|full-suite-boundary / make test|0，T01—T23/P01全部24项默认回归完成，无旧结果补作当前结果|
|qemu-normal-shell-boundary / python3 scripts/test_memory_shell.py|0，独立镜像中cowdemo/heapdemo/vmstat各退出0，22正常应用，无控制符号|

每个完整场景的当前日志在 full-suite-boundary/，结果与SHA关联见 result-association.json，实际模式见 fork-modes.json。T16/T19=eager，其他22项=cow。T14=1000、T18=8、T19重复2/limit0保持；T19重新实测17/19并完成全部失败/恢复，T02预期panic和T07持续运行观测保持。完整源码与初始快照、最终普通内核/程序/镜像/日志摘要在 final-integrity.json及delivery-source-manifest.json。运行后没有更改内核/用户功能代码。

本轮没有构建、程序清单、磁盘生成或升级逻辑改动，因此未重跑upgrade-test；sbrk不改ABI，原升级结果仍标为历史。没有fork性能算法变化，不重复12次对比矩阵，默认T23仍通过。正常Shell最终构建为cow，22应用不含私有探针，build/apps.rs只嵌入shell，nm额外核对missing_tables也不存在。原手动镜像SHA256仍05e3470688980223d43a202ef893a7c06d26005d7b212945b6825c11676d465d；优化目录build/fs.img仍不存在。没有提交、推送、发布、PR、main合并或标签移动。

结论：实际修复一项sbrk用户封装缺陷；非空undo和SharedFrame元数据失败新增覆盖、未发现回收内核缺陷。测试控制的退出取消按新窗口约束补齐。剩余具体边界见上文，不声称全局OOM或任意页表层级均可恢复。本轮范围完成后停止。
