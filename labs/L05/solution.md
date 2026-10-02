# L05 参考解释

WRITE=64，正常 write 传 fd、字节首地址和长度。用户函数没有调用内核 Rust 函数；ecall 触发 trap，内核从寄存器取值。T04 中 syscall(9999) 返回 ENOSYS=-38；ptr=0 与 `usize::MAX-3`、len=8 分别被范围和加法溢出检查拒绝，返回 EFAULT=-14。

`checked_user_range` 是纯整数逻辑，不做读操作。dispatch 检查通过之后的指针 `.read()` 才读取字节，随后 SBI 输出。零长度允许首地址等于槽位上界，但不能读上界后的第一个字节。

ecall 的返回位模式写入上下文 a0，用户按 isize 解释；PC 加 4 防止重执行 ecall。GETPID 只是槽位下标加 1。ABI 声明的其他常量并非全已实现，应读 dispatch 与版本说明。

## 交付验证范围

交付检查使用 M2 冻结基线（1c7f068）：实际 QEMU 的 T03/T04 通过。文档观察与该基线的源码和日志相互核对。
