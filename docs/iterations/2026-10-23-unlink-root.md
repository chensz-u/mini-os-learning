# 根目录 UNLINK 错误码修复（2026-10-23）

本轮先核对 PR #7 精确提交 `194deac5d7f261b6ac1757abb9b516a082a82597`。
CI run `39885557800` 三项成功，仓库仍私有、无合并冲突和阻断审查；已有独立
审查经本轮复核仍无阻断。绑定 head 普通合并于 2026-10-23T03:58:54Z 完成，
合并提交 `65682757c4dbb966620c15e50af9a8cfb9b1bc28`，远端 main 文件树与
已验证 head 一致。未恢复定时任务。门禁、命令及原始输出见
`.codex/pr7-merge-2026-10-23/`。

## 触发条件与最小修改

从合并后源码建立独立 `fix/unlink-root-20261023` 分支，初始工作区干净。
`unlink_at` 先调用寻找末级条目的 `parent()`；`/` 和 `///` 没有末级名称，
因此提前返回 EBUSY=-16，跳过目录检查。同样解析到根的 `/.`、`/..` 却返回
EISDIR=-21。项目自己的 ABI 规定 UNLINK 拒绝目录时返回 EISDIR；RMDIR 根目录
才返回 EBUSY。这是已有的错误码不一致，没有发现误删除或磁盘损坏。

先添加串行宿主测试和 T39 用户态回归，未改生产实现时两者均实际失败：
宿主为 `Err(-16)` 对 `Err(-21)`；真实 T39 记录 `path=/ result=-16`，随后
用户断言失败。此为预期 RED，不能算成功场景。原始磁盘计数、cwd/inode
在错误返回前后相同。

生产修改只有检查顺序：先解析目标并拒绝目录，再查找父目录和末级名称。
不修改 syscall 编号、文件删除、延迟回收或 RMDIR 逻辑。

## 回归合同

- 宿主逐一验证 `/`、`///`、`/.`、`/..` 返回 EISDIR，statfs、cwd 和根 inode
  不变，RMDIR `/` 仍返回 EBUSY。
- T39 在已有 `/da` 工作目录及文件存在时执行四种根路径，记录实际 errno、
  root inode、前后 cwd、空闲数据块/节点及逻辑字节数；同时断言 statfs 相关
  可变资源字段一致并重新读取原文件内容。
- 验收器绑定到路径测试阶段，核对四种拼写的顺序、精确字段/错误码、对象
  身份和前后资源。新增负例拒绝缺失、重复、提前、错误拼写、近似错误码、
  cwd/inode 不符或资源变化；原有路径/进程/回收检查不放宽。

证据目录 `.codex/unlink-root-2026-10-23/` 保存初始源码清单、历史运行材料、
RED/GREEN 命令与原始日志。旧实现 RED 与当前 GREEN 使用独立 Cargo target，
均单任务、低优先级；磁盘由测试入口独立生成。

## 本轮实际结果

| 命令/检查 | 实际结果 |
| --- | --- |
| `cargo test --locked -p fs-pack unlink_root_aliases -- --test-threads=1` | 修复前退出 101，修复后退出 0，精确用例通过 |
| `make test CASE=T39` | 修复前退出 2，真实用户断言显示 -16 对 -21；修复后退出 0，四种根路径均完成 |
| `python scripts/test_directory_acceptance.py` | 新协议接入前预期拒绝；接入后五项通过，新增一项包含 13 个篡改负例 |
| `make host-test` | 99 项 Rust、84 项 Python 通过，默认 ignored fixture 不计通过数 |
| `make fmt`、`make docs`、`git diff --check` | 均退出 0；记录收尾后再检查文档和差异 |
| `make test CASE=T36`、`make test CASE=T41` | 文件删除生命周期、双启动目录持久化均通过 |
| 三个 `scripts/test_{file,directory,memory}_shell.py` | 全部通过，目录入口包含双启动；最终 COW Shell 的 29 项普通应用及无控制符号检查通过 |

本轮共 1 次预期失败的 RED 启动、8 次 GREEN 启动；GREEN 均为默认 COW。
`red-commands.json`、`green-commands.json` 保存精确参数、UTC 起止和退出码，
原始输出在同名日志；`red-runtime.zip` 保留失败内核及日志，
`green-runtime.zip` 归档当前运行材料（也包含原有日志，不能将全部文件算作
新执行）。`final-integrity.json` 单独列出本轮实际启动、源码及 ELF/日志哈希。

独立审查核对生产差异、RED/GREEN、四条实际目标记录与验收负例，未发现阻断，
审查者未重复运行测试。主仓库手动镜像仍为
`05e3470688980223d43a202ef893a7c06d26005d7b212945b6825c11676d465d`，
`mini-os-v04/build/fs.img` 仍不存在。

本轮不扩展 POSIX、目录硬链接、故障恢复或新内核机制；没有改变构建与升级
逻辑，局部验证不冒称重新执行完整默认集合。正常 Shell 最后保留默认 COW
构建。后续上传仅为新草稿 PR，不包含自动合并新 PR 的授权。
