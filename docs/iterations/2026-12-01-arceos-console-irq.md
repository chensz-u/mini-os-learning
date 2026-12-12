# ArceOS Shell 的串口接收中断

普通用户 Shell 原先在空输入上重复执行 READ 和 YIELD。现在它调用 READ_WAIT，调度器可在两个键之间运行其他任务或进入 idle。旧内核对新调用返回 ENOSYS 后，同一个 Shell 进程继续使用原有读法。

## 从 UART 到等待任务

单核 virt 的设备树给 UART0 分配地址 0x10000000 和中断源 10。PLIC 的 hart 0 supervisor context 为 1。处理程序 claim 后屏蔽 UART 的接收中断，唤醒等待队列，经过设备访存屏障再 complete。用户进程读取暂存区或设备，成功写回用户内存后才推进暂存区游标。

等待条件在 ArceOS WaitQueue 的入队临界区内检查。已有暂存数据可直接继续，否则使能接收中断并读取线路状态。这样无论字节在入队之前还是之后到达，都有状态或中断可供观察。多读者唤醒后重新检查，只有实际取得字节的任务返回。[QEMU virt 平台](https://www.qemu.org/docs/master/system/riscv/virt.html) [PLIC 规范](https://docs.riscv.org/reference/hardware/plic/_attachments/riscv-plic.pdf)

## 目标系统证据

- 新测试程序在旧实现上收到 ENOSYS=-38，实际退出 101。接通后，两个真实处于 waiting 的子进程分别取得 A、B，父进程收回 65 和 66。关闭的 fd 返回 EBADF，坏写回地址返回 EFAULT，之后仍能读回感叹号。最后准确接收 1,024 个循环字母，校验和 112048，并从已关闭写端的管道读到 EOF。
- 对未插桩的普通 Shell，用 QEMU 的 `exec,nochain` 记录用户地址 0x10000 到 0x7fffff 的翻译块。打印提示符后，单独观察第二个 150 毫秒无输入窗口。轮询版记录 80,794 个用户翻译块，等待版为 0。两次随后均执行 `sum 19 23` 得到 42 并正常关机。翻译块计数只描述这两个样本。
- GitHub Actions 第 46684410819 次运行的默认 COW 和两种分配审计通过，交互 Shell 在第一条命令超时。原始串口表明远程固件使用 semihosting，本地固件使用 uart8250。两端固件文件哈希相同。接收路径因此直接读产生 IRQ 的 UART 数据寄存器，输出仍由固件负责。[OpenSBI v1.3 控制台实现](https://github.com/riscv-software-src/opensbi/blob/v1.3/lib/utils/serial/semihosting.c)

复现串口验收用 `python3 migration/arceos/io_audit.py --case tty`。普通 Shell 和持久磁盘入口分别使用 `shell.py --check`、`disk_shell.py --check`。串口、命令和二进制哈希保存在各入口的 `build/arceos` 结果中。此次适配范围是单核 QEMU virt 的第一路 UART。
