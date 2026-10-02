# L05：追踪 write 的边界

问题：用户字符串怎样成为内核逐字节输出？前置为第 08—09 章，基线为 `lesson-13`（M2）。本项为源码与运行观察实验，不修改实现。

## 准备与运行

在 Linux 仓库根目录执行；`git tag --list lesson-13` 应列出标签，缺失时先检查自己是否取得 M2。

```sh
REPO_DIR="$(pwd)"
git tag --list lesson-13
git worktree add --detach ../mini-os-L05 lesson-13
cd ../mini-os-L05
make test CASE=T03
make test CASE=T04
cat tests/logs/T03.log
cat tests/logs/T04.log
sed -n '1,100p' user/src/lib.rs
sed -n '1,100p' os/src/syscall.rs
```

T03 输出 sum=30、exit=7；T04 输出 unknown=-38、invalid=-14、overflow=-14 并完成。两项都不能出现 KERNEL PANIC、USER PANIC 或 fault。抄录 T04 的三个调用表达式与对应返回值，源码在 `user/src/bin/badsys.rs`。

## 参数表与解释题

以实际代码 `syscall(WRITE, [1, 0, 10])` 为例，填写 a7=64、a0=1、a1=0、a2=10、返回 a0=-14。对照 `println!` → Console → write → syscall → ecall → trap → dispatch → SBI 的链路，指出哪一步读取指针。

阅读 `learning-core::checked_user_range`，解释它为何先 checked_add。未知调用不会解引用参数；区间失败的 write 也不会解引用坏地址。M2 的范围检查不是 Sv39 页表隔离，不能据此声称用户自己无法读写其他物理区域。

讲给老师：“内核先把请求当整数参数检查，只有 fd 与整段范围合法才读取字节。错误码回到保存的 a0，用户从 ecall 下一条继续。stdout 的名字不代表已经有文件系统。”参考见 [solution.md](solution.md)。

## 恢复

本项不改源码，日志与构建产物被忽略。若自己做了额外改动，保存它们再清理，不能覆盖个人练习。

```sh
git diff --exit-code
cd "$REPO_DIR"
git worktree remove ../mini-os-L05
```
