# L15 参考解释

sum argc 应为 3：argv[0] 是 sum，argv[1]/argv[2] 分别是 10/20。shell 不在内核里求和，子 exec 从文件系统读取程序，入口接内核建立的参数栈，应用用 checked 十进制解析与 checked_add 得到 30。

初始 shell 为 PID 1，除 help/shutdown 内建外执行 fork/exec/wait。成功 exec 保留子 PID 与描述符但替换用户现场；父等待时 EAGAIN 后 yield，等子 Zombie 后取得 i32 状态并清表。普通 child 的 SHUTDOWN 不被允许，只有初始 shell 正常刷新并结束会话。

未知命令 ENOENT=-2，坏 ELF EINVAL=-22；它们没有成功替换原子 shell，子打印错误再 exit 127。非法指令则进入用户 fault 处理，以 -11 退出。父逐次回收后继续输入，后续 hello 是恢复证据之一。

255 字节行、至多 16 参数、ASCII 空白分词是当前边界。退格按字节删除，超长行整行丢弃，非法 UTF-8 行报错后重置，不提供复杂终端编辑或 shell 语法。

检查为 `make test CASE=T12`；日志序列、输出次数与错误分支共同构成证据。单独看到 ready 或 session-complete 不足以说明所有命令都经过实际执行。
