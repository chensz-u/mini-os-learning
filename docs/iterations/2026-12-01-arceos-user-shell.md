# 原 MiniOS 用户 Shell 在 ArceOS 上运行

在 RV64、单 hart、128 MiB RAM 上，`user-shell` 构建从用户态进入原 `user/src/bin/shell.rs`。外部命令经过原 Shell 的启动管道、fork、dup2、execv 和阻塞 wait。此入口从内置 ELF 目录启动；原教学内核的默认构建入口保留。

## 两个可以区分的失败

原先的迁移验收内核正常退出，串口驱动器实际发送 0/2 条命令，记录为 `shell-red`。接入串口读写后，真实 Shell 可以执行 help 和 shutdown；运行 `sum 19 23` 时原 Shell 报启动管道分配失败，记录为 `pipe-shell-red`。这个命令即使只有一个阶段，也会用一条管道确保父进程准备好全部子进程后再启动它们。

## 描述符和阻塞

进程表保存 16 个描述符。初始 0、1、2 为控制台，fork 复制描述符表，exec 保留该表，退出时释放全部句柄。dup2 替换目标后释放旧端点。每条管道有 1,024 字节环形缓冲，系统最多同时持有 6 条。读空或写满时，通过 ArceOS WaitQueue 登记并再次检查条件。关闭最后一个写端会唤醒空管道读者并返回 EOF；关闭最后一个读端会唤醒写者并返回 EPIPE。管道读取先向目标进程完成写回，再推进读指针。串口读取使用小型暂存区，在用户写回失败时保留待读字节。

## 本轮在目标系统观察到的结果

- 输入 `sum 19 23` 得到 `sum=42`。两阶段管道 `sum -5 8 | upper` 得到 `SUM=3`，三阶段管道 `sum 19 23 | upper | wc` 得到 `bytes=7 lines=1`。
- 原 hello 程序的退出值为 7。缺失程序的 exec 返回 ENOENT，Shell 回收该子进程，退出值为 127。
- cowdemo 在父子两侧改写共享页，子进程报告一次实际复制。heapdemo 从预留的 4 页、驻留 0 页开始，验证缩堆及重新扩堆的零值。vmstat 在本进程中读回 V1 统计和默认 COW 模式。
- 宿主验收按每条输入的回显划定范围，并核对外部命令的子 PID、成功或失败的 exec、退出、父进程收取和 Shell 阶段状态。对调消亡与收取顺序、换成其他 PID 或搬走结果的合成日志应当被拒绝。

## 运行

在仓库根目录运行 `python3 migration/arceos/shell.py` 进入交互式串口，输入 `shutdown` 退出。运行 `python3 migration/arceos/shell.py --check` 可自动执行上述命令。原始串口、构建日志和核验摘要位于 `build/arceos/shell-serial.log`、`shell-build.log` 和 `shell-result.json`。本轮工作树中的独立证据保存在忽略的 `.local-evidence/arceos-delivery-2026-12-01/`。
