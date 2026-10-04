# 验证记录

## v0.5 开发版本地验收 — 2026-10-04

累计生命周期、fd、COW/按需堆、失败回滚和内核地址空间改进的当前源码，实际默认 T01—T29/P01 共 30 场景通过；T14=1000、T18=8、T19 repeats=2/limit=0。宿主 54 Rust/32 Python、格式与文档通过；另完成 12 次 eager/COW 对照、六会话升级及正常 Shell 三个内存程序。完整回归后 T29 增加子页实际值断言并定向重跑通过，证据按源码快照分别关联。

硬件访问结果、资源常驻基线和开发中失败见[内核地址空间记录](iterations/2026-10-04-kernel-address-space.md)。[集成核对](iterations/2026-10-04-github-integration.md)描述上传范围与敏感信息检查；GitHub Actions 结果需按实际提交查询，不与本地结果混用。

## v0.4.1 本地验证 — 2026-10-03

零长度 READ 的回归先实际失败：非法 fd 得到 0 而非 -9。移动 stdin 的零长度返回位置后，T12 通过；补测非法、已关闭、只写 fd 的 EBADF，长度/指针错误优先级，合法文件零读前后偏移不变，stdin 不吞掉后续 capacity 命令。fscheck 按独立 fd 读到的实际内容比较，不依赖 note 为固定文本。

使用独立 Cargo target，串行低优先级执行完整 `make test`：T01—T13/P01 全 14 场景通过。`make host-test fmt docs` 通过：54 项 Rust、11 项 Python、22 章/17 实验/77 文档。

`make upgrade-test` 在临时副本和独立镜像中实际完成五次 QEMU 启动：v0.3 程序写用户文件；当前内核运行旧镜像时 ls 返回 ENOENT；离线更新后 ls/ps/free、中文引号、完整八条 history 和自定义 note 的 fscheck 正常；重启读回用户内容且只读摘要不变；另验证空 note 的 fscheck。历史构建使用单独 target，避免不同源码快照共用产物目录时调用到旧工具。该测试已接入 CI。

原手动 fs.img 的 SHA256 仍与本轮前相同；没有安装工具、重启 WSL 或停止其他项目。提交 `7d2449ef0be21d6e64c46cf11bca9b4d653394ce` 的 [CI](https://github.com/chensz-u/mini-os-learning/actions/runs/37036844807) 全部成功，包括新增旧镜像升级检查与两个历史版本 job。[v0.4.1 附件](https://github.com/chensz-u/mini-os-learning/releases/tag/v0.4.1)从干净标签构建，解包后的全部摘要匹配，并实测空/自定义 note 的 fscheck、查询、中文引号写入及重启读回；上传后下载摘要与本地相同。

## v0.4 本地验证 — 2026-10-03

仍使用已配置的 WSL Ubuntu 20.04、Rust 1.85.0 和 QEMU 4.2.1。独立工作目录与 Cargo target，低优先级、单核亲和性及单构建任务；没有安装工具、重启 WSL 或停止其他项目。

`make host-test`：44 项 learning-core、10 项文件/打包/更新 Rust 测试，以及 11 项 Python 回归全部通过。更新测试中另有一个被父测试实际调用的 ignored 子进程夹具，不计作独立用例。`make fmt` 通过；文档检查为 22 章、17 实验、75 文档，本地链接有效。

完整 `make test` 的 T01—T13 与 P01 共 14 场景全部通过。T08 新增受控页耗尽时 ELF 装载 ENOMEM、坏 ELF EINVAL；T12 新增引号/UTF-8/空参数、UTF-8 退格、只读查询及无效缓冲区、八条 history；T13 填满八个进程槽、回收七个子进程再重用，十三个 fd 用满后 close/reopen，超限 console 返回 EINVAL，最后 Frame 为零。

宿主更新测试验证替换、添加及缩短程序后用户文件仍在；普通数据文件同名、目录/总数据配额用满、非法输入/布局/选项、符号链接都拒绝，原映像字节不变。Python 回归启动独立暂停的 QEMU，确认其 OFD 映像锁与更新入口的 POSIX 锁冲突，更新被拒绝。

原主目录的手动 `build/fs.img` 在测试前后 SHA256 相同。Windows 中创建的独立 worktree 使用相对 Git 指针，已确认 Windows 与 WSL 都可读；不修改共享 Git 配置。

提交 `ade05e3b2efb4d2dbb7e2feffa73fc41f0b95b2a` 的 [GitHub CI](https://github.com/chensz-u/mini-os-learning/actions/runs/37034741135) 已成功：当前版本检查与 v0.1/v0.2 历史版本检查均通过。页片段复制的实际速度倍数没有测量；任意堆 OOM、损坏元数据、强停恢复、内核阻塞/抢占仍不在本轮能力范围。

L16/L17 在独立副本中实际执行 starter → 预期失败 → solution → 恢复：L16 的两个引号解析测试失败后通过；L17 的 T13 请求长度断言失败后通过，源码差异恢复为空。Windows PowerShell 的 `-LowImpact` doctor 入口已实测通过。

[v0.4.0 附件](https://github.com/chensz-u/mini-os-learning/releases/tag/v0.4.0)从干净标签重新构建，解包后全部内部摘要匹配；真实 QEMU 执行 ls/ps/free、中文引号写文件，正常关闭后重启读回。第二次只读后的磁盘摘要不变。上传后重新下载的附件摘要与本地相同。

## M3 已发布快照的验证

2026-10-02，在 WSL2 Ubuntu 20.04、Rust 1.85.0、QEMU 4.2.1、单 hart 的 RISC-V64 virt 中执行。完整工具版本与固件摘要见[环境实测](demos/m3-environment.txt)。记录覆盖本项目的有界教学工作负载。

## 已执行的功能检查

`make host-test`：42 项 learning-core Rust 测试、4 项文件与打包器 Rust 测试、3 项运行器真实子进程回归全部通过。运行器回归另在 Python `-O` 下通过。

`make test`：以下 13 个场景全部通过；规则与输入见 [cases.json](../tests/cases.json)。T02 是预期 panic；T07 需要持续运行至观察窗结束；其他场景要求正常完成。

| 场景 | 实际检查 |
| --- | --- |
| T01 / T02 | 本项目入口、栈与静态值；受控 panic 和正常标记缺席 |
| T03 / T04 | 用户求和与退出 7；未知调用、越界和溢出返回错误 |
| T05 / T06 | 故障和断点后正常任务继续；yield 输出交替推进 |
| T07 | 不 yield 的循环旁，peer 完成，时钟至少触发三次 |
| T08 | 页预算耗尽后回收；相同虚拟地址分别读回 111、222 |
| T09 | 合法跨页返回 2，无效末页返回 -14，保护异常后 peer 继续 |
| T10 | 六轮 fork/exec/wait，父子数据独立，退出 23，页数恢复基线 |
| T11 | 同一映像两次启动，写 14 字节，重新挂载读回 persisted-2026 |
| T12 | 完整 help 响应、命令错误、文件执行、坏 ELF、故障续行与长行恢复 |
| P01 | 父先退出，子 wait 无子返回 -10，孤儿退出释放全部页 |

T11 同时要求第二次只读后的映像摘要与第一次写后摘要一致；[两次启动日志](demos/m3-persistence.log)和[摘要记录](demos/m3-persistence.json)共同作为证据。只检查摘要相等不足以证明文件内容正确。

源码审查后修复了文件块缓存空分配、孤儿进程自收养、串口输入过早与相对构建目录四项问题。`scripts/windows.ps1` 的 doctor 入口已在 Windows PowerShell 实际执行；从另一工作目录使用相对 CARGO_TARGET_DIR 构建也通过。

## 教材和版本检查

本地检查确认 22 章教程、15 个实验、Markdown 代码块配对和文档链接可达。M1/M2 的四组 starter/solution 补丁已执行检查、故障观察与恢复；M3 实验对应上表已执行的内存、进程、文件和命令路径。参考答案解释已有源码与结果，不声称另有未经执行的实现。

代码格式检查通过。本项目尚未组织外部学生试读，文字清晰度与教学效果不由这些机器检查自动证明。

## 独立复现与远程验证

在 Linux 原生文件系统新克隆 `v0.3.0` 对应提交 `15d93539c5d852d340eb0970c0ddef07d213eab0`，重新执行 doctor、fmt、docs、host-test、完整 test，全部通过；[该次 13 场景结果](demos/m3-clean-results.json)记录实际覆盖项。另一独立克隆先后检出 v0.1.0 和 v0.2.0，分别重新运行全部对应宿主/QEMU 测试，均通过。

[GitHub CI](https://github.com/chensz-u/mini-os-learning/actions/runs/36999692362) 的完整 M3 job 和两个历史版本 job 全部成功。远端为 Ubuntu 22.04、Python 3.10.12、Rust 1.85.0、QEMU 6.2.0；[工具输出](demos/ci-environment.txt)与本地 4.2.1 环境分别记录，不把一次成功推广为所有版本兼容。

三个里程碑附件均由相应干净标签重新构建。M1/M2 附件使用 T01 启动演示；M3 使用 shell 内核与新生成的独立初始映像。已逐个解包、检查内部全部 SHA256、在 QEMU 启动；M3 另执行 hello、sum、writefile、cat 与 shutdown。上传后再从 GitHub 下载三个压缩包，摘要全部匹配。附件与说明见[三个版本发布页](https://github.com/chensz-u/mini-os-learning/releases)。

在已登录的 GitHub 目标页面逐一检查了 00、05、06、20 章及 memory、processes、files 设计页的全部 7 张 Mermaid 图，均完成渲染；页表图和状态图另作视觉核对。没有以本地代码块配对检查代替 GitHub 页面验收。

历史启动内核另在 QEMU `-S -s` 下连接 GDB，依次停在 `_start` 和 `rust_main`，检查 sp、pc、栈底/栈顶后继续到正常关闭。第 06 章当前修订补充 `set language c`，使两条 C 类型转换表达式能在 Rust 调试帧下正确解析；旧标签保持原样，调试步骤以当前修订说明为准。

文件持久性仅验证正常 close/exit/shutdown 后重新挂载。当前没有多核、浮点现场、网络、GUI、完整 POSIX 或突然断电恢复。

## 2026-10-03 本地阻塞等待与稳定性改进

本段为新一轮记录，历史段落不改写。实现固定本地提交 ba2795a6fc7d530c0dd1b60c818de92618eb3846，最新远程发布仍是 v0.4.1，本轮没有远程写入。T10 smoke后，T14 100/1000轮、T15固定种子600操作、T16受控Frame/buffer失败和T17阻塞等待/等待孤儿/idle验证通过。54 Rust、12 Python、18 QEMU场景及6阶段旧镜像升级通过；新增L18临时副本基线成功/目标运行预期失败/solution成功且diff恢复。只读磁盘探针实测预期VirtIO写错panic，未实现I/O恢复。

源码/设计/命令与日志索引见[本轮记录](iterations/2026-10-03-blocking-wait.md)。T14每轮Frame13、实际堆53568字节保持基线；T17结束前Frame14、堆57920字节回基线，不能外推整个系统无泄漏。试用方案仅准备。手动磁盘不用于任何破坏性实验；原开发记录保留历史快照。本轮docs/fmt最终检查与摘要复核结果另附收尾记录。

收尾 make docs 与 make fmt 通过：22章、18实验、84文档、7Mermaid；本地链接及旧标签检查通过。主仓库工作区仍干净，手动fs.img收尾SHA256与开始相同。无新远程CI/PR/发布。本轮本地完整日志未上传。

收尾run.py拒绝T15/T16手动/缺盘启动的宿主回归先RED后GREEN；最终make host-test为54Rust与12Python（运行器4/更新3/构建5）。既有QEMU场景与升级使用的runner.boot未改；没有额外远程操作。
