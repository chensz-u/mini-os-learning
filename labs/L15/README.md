# L15：从一行命令追踪到新用户程序退出

问题：shell 如何组合输入、进程、ELF 与文件服务？前置为第 17—21 章，基线为 M3 `lesson-21`。本项先自动运行，再手动讲解，使用有界的前台命令。

## 自动观察与源码入口

```sh
REPO_DIR="$(pwd)"
git status --short
git tag --list lesson-21
git worktree add --detach ../mini-os-L15 lesson-21
cd ../mini-os-L15
make test CASE=T12
cat tests/logs/T12.log
cat user/src/bin/shell.rs
cat user/src/bin/sum.rs
grep -nE 'exec_current|read_program|wait_current|fork_current' os/src/task.rs os/src/fs.rs
grep -nE 'READ|EXEC|SHUTDOWN' os/src/syscall.rs
```

找到两次有效 sum=30、错误整数、溢出、usage、缺文件、写后读回、未知 exec、坏 ELF、fault 后 hello、退格纠错、超长行和最终 session-complete。T12 在 shell ready 后喂输入，避免启动期串口字节丢失干扰观察。

## 手动走一次完整路径

`make run` 后在 `mini-os>` 输入 `sum 10 20`。依次定位：SBI 字节输入 → shell 固定行缓冲 → fork 父/子返回 → 子 exec 字符串 → 文件系统读 sum ELF → 校验和建立地址空间/参数栈 → sum 读 argc/argv → write 输出 → main 返回 0/exit → 父 wait → 提示符。

再输入 `sum nope 20`、`unknown`、`fault`、`hello`、`shutdown`，记录每个 child exit 与提示符是否恢复。hello 的 7 是约定结果；unknown 以 127 退出；用户 fault 以 -11 结束；不能用“非零退出”笼统断言内核坏了。

解释题：如果 shell 成功直接 exec sum 而没有 fork，为什么输入循环不会回来？exec 替换当前程序与栈，sum 退出后原 shell 已不存在。另解释 help 为什么不是 ls：help 打印可用命令说明，没有查询根目录内容。参考 [solution.md](solution.md)。

讲给老师：“shell 是用户进程，内核负责机制，命令是磁盘 ELF。父保留输入循环，子替换程序并退出，父收结果。错误路径也回到提示符，所以前面的机制被串成可观察的完整流程。”

## 恢复

```sh
git diff --exit-code
cd "$REPO_DIR"
git worktree remove ../mini-os-L15
```

保留需要的个人修改和映像文件后再移除。没有使用宿主真实磁盘，未实现引号、管道、重定向、子目录或后台任务。
