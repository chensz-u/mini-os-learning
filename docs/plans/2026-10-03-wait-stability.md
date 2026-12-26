# 本轮稳定性与阻塞 waitpid 设计、实施计划（2026-10-03）

基线：main 与 feat/v04 均为 883c720，干净；复用 mini-os-v04。主手动镜像 SHA256 05E3470688980223D43A202EF893A7C06D26005D7B212945B6825C11676D465D。源码确认用户等待重试、共享 trap 栈、内核 Bare；历史完整检查不算本轮通过。已重跑 T10 smoke，通过。

本轮仅本地修改、测试、文档。单核/8槽/eager fork 不变。独立 Cargo target /root/.cache/minios-v05-local-target，nice19/taskset0/单任务；旧源码另建 target。只使用独立测试镜像，禁止修改手动磁盘与远程。

## 设计与取舍

选择 syscall 边界状态机，拒绝挂起内核调用栈方案（引入每任务内核栈/上下文，成本更高），拒绝把旧 260 静默改成阻塞（破坏旧 ABI）。WAITPID=260 保持原非阻塞；WAITPID_BLOCK=1004 新增，用户封装优先调用新接口，仅遇 ENOSYS 回退旧重试。TASK_WAITING=4 保留原状态编号及结构大小。

Task 保存 waiting 条件（子 PID 或任意子、i32 状态地址），Context 中 PC 已跨过 ecall；进入 Waiting 后不返回用户。单核 SIE 关闭保证检查/记录等待条件/状态转换连续，子退出后 scheduler 完成等待，写回成功后才清 Zombie；失败唤醒父返回 EFAULT，保留子记录供重试。已退出子同步回收；无子 ECHILD；坏指针先 EFAULT（有匹配子时）。父先退出沿用孤儿策略，但 Waiting 父也算存活。多个子与指定 PID 使用同一匹配规则。

next 扫描 Waiting 并完成事件，再轮转 Ready；无 Ready 但有 Waiting 时进入 Bare idle，用 SIE 关闭、STIE 开启的 WFI+读取 sip.STIP 并重新设置 timer，不递归挂起 trap。不允许把等待当系统完成。没有 Waiting/Ready 才检查零 Frame 并关闭。WFI 允许伪唤醒，因此反复重查；规范见 https://docs.riscv.org/reference/isa/priv/machine.html 。子等待本身没有外部完成源，全等待正常树不应发生；测试专用 timer 等待验证 idle 实际路径，不伪装成串口阻塞。

失败注入只在 T16/T17 cfg(test_hooks) 编译：Frame 分配前的倒计数一次失败、用户复制 Vec/READ Vec 的一次失败、等待状态写回失败、idle timer 事件。正常编译没有控制接口与注入状态；1100 专用测试号普通版本 ENOSYS。RAII 回收临时页，exec 仅成功后替换原 Memory，fork 仅复制成功后分配 PID/表项。设备 I/O 仍属 easy-fs 无错误返回接口，单独审计记录，不扩大重写范围。

## 顺序及验收

- [x] 核对 Git/日志/镜像，T10 smoke。
- [x] T14 单次运行生命周期 100 轮后 1000 轮；检查退出23、独立内存、槽重用及稳定 heap/Frame；输出每100轮指标。
- [x] T15 固定种子有界文件操作与模型；输出失败种子、步骤序列，权限/offset/fd回收核对，独立镜像。
- [x] T16 分配注入预期失败 -> 最小钩子 -> fork/exec/buffer 恢复；检查 heap/Frame、fd offset和旧内存。
- [x] T17 新调用初始 ENOSYS 失败 -> Waiting/唤醒/idle 实现 -> 多子/指定/预退出/无子/坏指针/迟写失败/父先退出/无关任务/单次调用/回收检查。
- [x] 定向后完整 host-test/fmt/docs/test/upgrade-test；旧镜像260/data保留。
- [x] L18 固定本轮本地基线补丁 starter失败/solution恢复实际跑；独立解释题及未开展学生试用方案。
- [x] 更新设计/教程/验证/新开发记录/session_summary，审阅改动、原磁盘摘要、无远程写入。

定向命令 make test CASE=T14/T15/T16/T17；T14 使用 MINI_OS_ROUNDS=100 或1000，在编译构建脚本中固定轮数，同次启动循环。测试日志 tests/logs/T*.log 与 .local-evidence/v05-logs。要求先验证新增阻塞请求缺失 ENOSYS、注入缺失 ENOSYS 的 RED，然后再实现。失败复现日志保留；最终测试不以 Frame 零替代整个堆证明。

收尾：实现本地提交ba2795a；18机器场景、54Rust、12Python、升级6阶段、L18 RED/GREEN及docs/fmt均通过。只读设备panic为预期边界复现，未修复设备恢复；历史镜像保持。实际记录见../iterations/2026-10-03-blocking-wait.md。
