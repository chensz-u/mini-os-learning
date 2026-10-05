# 20：把已有能力串成命令行

本章回答：输入 `sum 10 20` 之后，用户 shell 怎样调用前面的机制？前置为第 09、17—19 章，使用 M3 `lesson-20` / `v0.3.0`。宿主命令在 Linux/WSL2 仓库根目录执行；`mini-os>` 提示符之后才是本项目用户程序的输入。

## 先体验，再给每一步找源码

```sh
make run
```

看到 `[fs] mounted image`、`[shell] user mode ready; type help` 和 `mini-os>` 后逐行输入：

```text
help
hello
sum 10 20
writefile note.txt hello
cat note.txt
fault
hello
shutdown
```

hello 打印 `Hello from mini-os!` 与 `USER hello sum=30`，按测试约定以 7 退出；7 是这份教学应用的刻意结果，不是 shell 崩溃。sum 输出 `sum=30`、退出 0；写文件报告 bytes=5，cat 打印 `[cat] hello`。fault 触发用户非法指令 cause=2，shell 收到 -11，随后 hello 仍执行。shutdown 刷新缓存并返回宿主提示符。

## 一条命令的完整路径

```mermaid
sequenceDiagram
    accTitle: 用户命令的执行路径
    accDescr: shell 读取命令后 fork，子进程从文件系统 exec，退出后父 shell wait 并继续提示。
    participant s as 用户 shell
    participant k as 内核
    participant f as 文件系统
    s->>k: read(0) 读字节
    k-->>s: 字节或无输入
    s->>k: fork
    k-->>s: 父得 PID，子得 0
    s->>k: 子 exec 命令字符串
    k->>f: 按名字读取 ELF
    f-->>k: ELF 字节
    k-->>s: 恢复子的新程序现场
    s->>k: 新程序 write 或文件 syscall
    s->>k: 子 exit(code)
    s->>k: 父 waitpid
    k-->>s: PID 与退出码
    s->>s: 再显示提示符
```

[shell.rs](../../user/src/bin/shell.rs) 在 U 态读取单字节。read 当前没有输入时返回 0，shell yield；有字节时存到固定缓冲并回显，回车后处理。help 和 shutdown 是 shell 内建；其他行 fork，子 exec 整条命令，父用 waitpid 等待并打印 child exit。

shell 场景的后续 exec 严格读文件系统。初始 shell 内嵌只是为启动提供入口，不能据此把其他命令执行描述成“内核内置函数”。内核加载 ELF、建立参数栈与恢复 Context；应用自己的 main 接 argc/argv，sum 才读取两个参数并计算。

## 错误也属于正常教学路径

在提示符测试 `sum nope 20`、`sum 9223372036854775807 1`、`sum`、`cat missing.txt` 和 `unknown`。分别观察整数格式错误、求和溢出、用法提示、ENOENT=-2 和 exec 不存在=-2，提示符都应继续。未知命令子进程打印 exec failed 后以 127 退出，父负责回收。

输入上限 255 字节；超过后整行报 line too long 并在下一行恢复。Backspace/DEL 在未溢出的行里删除最后一个字节，非 UTF-8 完整行报错清空。参数按 ASCII 空白分词，最多 16 个；不解释引号、管道和重定向。因此 writefile 的 text 是一个不含空白的参数，`writefile note.txt hello world` 不是本版用法。

## 用自动输入复核完整流程

```sh
make test CASE=T12
cat tests/logs/T12.log
```

T12 使用独立测试映像，依次覆盖空行、有效/错误参数、文件读写、fscheck、坏 ELF/data 文件 exec、未知命令、fault 后继续、退格纠错和超长行，再正常 shutdown。它检验实质输出和次数/顺序，不只检验一个最终标记。手动体验映像不会由这个测试覆盖。

完成 [L15](../../labs/L15/README.md)，把 `sum 10 20` 的每段路径定位到 shell、ABI、syscall、进程、ELF 和应用源码。解释题：父 shell 为什么不能直接成功 exec sum？那会把 shell 自己替换，命令结束就没有原来的输入循环。先 fork 才保留父 shell。

讲给老师：“shell 是普通用户进程，它组合 read、fork、exec、wait；内核提供机制，sum 是从磁盘加载的用户程序。错误子程序结束并被回收，父 shell 继续等待下一行。”

## v0.5：管道和文件重定向

M3 的命令语法与输出仍描述 `lesson-20` 历史快照。当前 v0.5 Shell 在完整解析语法后才打开重定向文件、创建匿名管道并 fork 阶段。每条命令最多 255 字节、每阶段最多 16 个参数、最多 4 阶段；支持未引用的 `|`、首阶段 `<`、末阶段 `>`/`>>`。引号内或转义的操作符作为普通参数。内置 `help`、`history`、`shutdown` 只能独立执行；`;`、`&&`、`||` 和后台 `&` 不支持。

在 `mini-os>` 逐行输入下面的例子。`cat` 输出裸字节，所以文件内容后面紧接 Shell 的任务退出记录是正常现象；`wc` 的字节数基于输入字节，不按 UTF-8 字符计数。

```text
writefile note.txt abcXYZ
cat < note.txt | upper
cat note.txt | upper | wc > result.txt
cat result.txt
writefile append.txt A
cat note.txt >> append.txt
cat append.txt
shutdown
```

预期管道输出 `ABCXYZ`；`result.txt` 内容为 `bytes=6 lines=0`；追加文件内容为 `AabcXYZ`。`upper` 只转换 ASCII 小写，二进制数据的 NUL、0xff 和换行都保持为字节。Shell 用新增 `EXECV` 参数向量启动各阶段，空参数、空格、UTF-8 和字面操作符不会经过重新拼接。

重复执行 `make test CASE=T34` 会创建独立测试映像，自动完成命令、关闭和同一映像第二次启动，验证重启后结果仍在。完整的 fd 引用、管道阻塞与验收边界见[管道与 Shell 设计](../design/pipe-and-shell.md)和[本轮迭代记录](../iterations/2026-10-04-pipe-and-shell.md)。

[上一章](19-files-and-descriptors.md) · [下一章](21-reproduce-and-debug.md) · [M3 演示](../demos/m3-shell-and-files.md) · [返回索引](../index.md)
