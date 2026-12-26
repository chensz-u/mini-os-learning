# easy-fs 读取边界与固定种子模型验证（2026-10-22）

## 目标与设计

基线 `50080d5818f26197f944af2c5840944eecf33980`，独立工作区 `mini-os-next`，
本轮不改变已冻结的第二批上传提交。用户最新已授权第二批在精确提交 CI 全部成功、
无冲突和阻断问题后合并；本轮新代码另行验证，不混入该提交。

已复现公开 `Inode::read_at` 经由 `DiskInode::read_at` 计算 `offset + len`，
极大偏移在 debug 构建发生溢出 panic。修复让超过 EOF 的读取稳定返回 0 且不改缓冲区，
正常读仍按 EOF 截断。选择饱和加法后取 EOF 上界，避免新增接口、依赖和文件定位功能。
不更改写入前已经通过 checked_add 校验的内部写路径。

当前系统调用层的 `OpenFile::read` 另有溢出检查，因此需要区分库接口缺陷与用户态可达性；
不能据此声称用户程序已经能触发内核崩溃。扩大到日志式掉电恢复或全局 OOM 传播成本更高，
与这个边界没有直接依赖，本轮不实施。

## 实施与验收计划

技术栈为现有 Rust/easy-fs、固定种子的内存磁盘测试和真实 RISC-V QEMU。
按 TDD 先证明边界失败，再做最小修改；模型测试使用独立字节数组作为预期值，
覆盖写入、覆盖写、跨块读取、清空后重新写入和 ENOSPC 失败后的数据/资源保持与重试。

- [x] 保存源码与手动磁盘基线，使用独立 Cargo target、低优先级及单任务。
- [x] 正式维护位置添加极大偏移回归，保留旧实现 RED 输出。
- [x] 修复并在 debug/release 模式验证 EOF、空读、末字节与缓冲区尾部保持。
- [x] 固定种子有界模型序列输出种子与操作记录，核对文件内容、长度和回收后的空间统计。
- [x] 运行相关宿主测试、实际 T11/T39 与普通文件 Shell、格式/文档检查。
- [x] 保存源码/ELF/日志哈希，独立审查，更新记录与 session_summary。

## 环境记录

应用工作区工具因聊天根目录不是 Git 仓库而无法创建工作区，改用本仓库的 Git worktree。
新 worktree 初始 Windows 绝对 gitdir 不适用于 WSL，已仅将新目录的 `.git` 指针改为相对路径，
未修改共享工具、网络配置或其他项目。证据目录 `.local-evidence/fs-io-boundary-2026-10-22/`。

## 修改与失败证据

`easy-fs/src/layout.rs` 仅将读取上界的普通加法替换为 `saturating_add`，再取文件长度上界。
当偏移在 EOF 之后时，现有提前返回分支返回 0，不触碰块索引或目标缓冲区。
没有修改写入算法、内核 ABI、磁盘格式或用户应用。

`tools/fs-pack/tests/io_boundaries.rs` 是正式维护的三项宿主回归：

1. 极大偏移、空缓冲区、空文件和末字节读取，核对返回长度及未写尾部。
2. 小容量磁盘耗尽后跨空洞写入返回 NoSpace，原内容、长度和空间统计不变；
   释放填充文件后同一写入成功，空洞全部为零，最后回收恢复预热基线。
3. 四个固定种子各运行 96 步，以独立 Vec 为内容模型；强制覆盖直接块到一级间接块、
   一级到二级间接块边界，并核对覆盖写、空洞、读取、清空、无效写及重新打开后的长度和内容。
   失败输出种子与操作序列，可重现。

旧代码实际 `red-read-boundary.log` 在 `layout.rs:292` 发生 `attempt to add with overflow`，
退出 101。修复后同一边界测试以及新增组合测试在 debug/release 下各 3/3 通过。
独立只读代码审查未发现阻断问题；审查未代替本轮实际测试。

## 实际命令与结果

命令均通过本地证据目录的 `run.py` 执行，记录完整参数、UTC 时间、退出码与源码指纹；
前缀为 `nice -n 19 taskset -c 0`，`CARGO_BUILD_JOBS=1`，
`CARGO_TARGET_DIR=/root/.cache/minios-fs-io-20261022`，清除 MINI_OS_* 和 FORK_MODE 环境覆盖。

| 命令 | 结果 | 原始日志 |
| --- | --- | --- |
| 旧实现的单项 EOF 边界测试 | 预期 RED，退出 101 | red-read-boundary.log |
| `cargo test --locked -p fs-pack --test io_boundaries -- --test-threads=1` | 3/3，退出 0 | final-io-debug.log |
| 上述命令增加 `--release` | 3/3，退出 0 | final-io-release.log |
| `make host-test fmt docs` | 94 Rust、65 Python 通过；2 个 fixture helper 保留 ignored；退出 0 | final-host.log |
| `python3 .local-evidence/fs-io-boundary-2026-10-22/targeted.py` | T39、T11 通过，共 3 次真实启动 | qemu-targeted.log |
| `python3 scripts/test_file_shell.py` | 通过，退出 0 | shell-file.log |
| `python3 scripts/test_directory_shell.py` | 两次启动及持久化通过，退出 0 | shell-directory.log |
| `python3 scripts/test_memory_shell.py` | 三条内存命令、29 项普通应用、测试控制符号缺席，退出 0 | shell-memory.log |
| `make fmt docs`、`git diff --check` | 最终文档与差异检查 | final-format-docs.log、final-diff-check.log |

完整宿主检查后只补充测试的失败诊断与重新打开后的长度断言，随后重新执行了最终 debug/release 测试。
宿主总数包括 2 次单独调用的失败注入 fixture helper；默认测试中仍为 ignored，不修改原有执行语义。

7 份本轮启动元数据均为默认 COW、退出 0、未超时，源码指纹一致：
`50080d5` 加运行差异 SHA256 `a3d11f5373b6e6b33e84341d84d5b8a456220122eae8d926d42a9effdc18e7c6`。
`final-integrity.json` 逐份核对日志、对应 ELF 和源码指纹；最终正常 ELF SHA256 为
`214dcd2f7cd2502afb53945869098d68d7abb96ca3cd1df32a67f2f2b59069f9`。
`delivery-source-manifest.json`、源码 ZIP 和差异保存最终源文件，
`delivery-artifacts.zip` 保存原始日志、启动元数据、ELF 和应用，不打包磁盘。

两处手动磁盘与开始时一致：`mini-os-v04/build/fs.img` 不存在；
`mini-os-learning/build/fs.img` SHA256 仍为
`05e3470688980223d43a202ef893a7c06d26005d7b212945b6825c11676d465d`。
所有启动只使用 `mini-os-next/build/test-*.img`，不触碰手动镜像。

## 证据边界与后续

本轮宿主模型覆盖 384 步有界序列及每种子的固定边界操作，不是穷举或并发模型检查。
资源断言比较 SpaceInfo 的块与 inode 数量，不证明原始位图逐位相等。
NoSpace 用例证明首次数据块分配失败的状态保持与重试，没有声称覆盖部分分配后的所有撤销路径。
复制内存磁盘字节后重新打开证明正常同步后的可读取性，不证明突然断电恢复。

QEMU 验证正常文件操作集成，没有新增 seek 接口来制造极大偏移。
本轮未重跑完整 42 场景、旧镜像升级或性能矩阵：生产修改仅为读取边界算术，
构建、ABI、磁盘格式和升级工具均未改变。前两批完整回归仍属于其各自冻结源码，不能冒充本轮结果。
后续更高成本的方向是独立镜像上的损坏检测和掉电模式调查，应先形成复现，再决定是否增加恢复机制。
