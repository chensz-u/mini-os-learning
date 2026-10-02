# L13：结束以后，什么已经释放，什么还要等待

问题：子已经退出，为什么表项还叫 Zombie？前置为第 14、17 章与 L12，基线为 M3 `lesson-21`。本项观察页释放和结果回收的分工。

## 准备与运行

```sh
REPO_DIR="$(pwd)"
git status --short
git tag --list lesson-21
git worktree add --detach ../mini-os-L13 lesson-21
cd ../mini-os-L13
make test CASE=T10
cat tests/logs/T10.log
grep -nE 'exit_current|Zombie|memory.take|wait_current|Task::empty|INIT_FRAMES|baseline restored' os/src/task.rs
grep -nE 'waitpid|EAGAIN|yield_now' user/src/lib.rs
```

记录每轮子 exit=23、父 wait 返回检查、`baseline restored frames=...`；应有六次恢复，最后 all frames reclaimed 和 T10 complete。帧统计的基线是父仍运行时的初始页数，不要求每轮为零。把你的实际数、次数和最终条件分别写出。

## 追踪释放和清表

exit 存 i32 退出码、变 Zombie、`memory.take()` 释放页表与用户页，同时关闭普通描述符。wait 找调用者的子进程，若活跃返回 EAGAIN；若 Zombie，先向父的有效可写区复制退出码，再清 Task 表项。坏状态地址返回 EFAULT，保留结果，避免错误参数永久吃掉退出码。

用户 waitpid 封装遇到 EAGAIN 就 yield 并重试。它表现为等待，却没有把内核函数停在半途保存栈；这和当前共用内核启动栈的前提一致。

解释题：如果 exit 把整个 Task 立即清空，父 wait 还能拿到 23 吗？不能，父子关系和退出码已经丢失。如果 exit 不释放用户页、只设 Zombie，会怎样？退出项会暂占页；这并非本项目当前行为。参考 [solution.md](solution.md)。

讲给老师：“退出先释放地址空间并留下结果，等待再读取结果并清表。这使父看得到子退出码，又不会让已经结束的子继续占用户页。六轮检查回到父基线，全部任务结束再检查零页。”

## 恢复

```sh
git diff --exit-code
cd "$REPO_DIR"
git worktree remove ../mini-os-L13
```
