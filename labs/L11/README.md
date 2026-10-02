# L11：用户参数跨页，起点检查为什么不够

问题：一个合法起点是否保证后面的整段数据合法？前置为第 09、15—16 章，基线为 M3 `lesson-21`。本项为边界运行与源码观察，不把任意用户地址直接交给内核裸指针。

## 准备与运行

```sh
REPO_DIR="$(pwd)"
git status --short
git tag --list lesson-21
git worktree add --detach ../mini-os-L11 lesson-21
cd ../mini-os-L11
make test CASE=T09
cat tests/logs/T09.log
cat user/src/bin/protect.rs
grep -nE 'fn valid|checked_add|while at|fn copy_in|fn copy_out' os/src/mm.rs
grep -nE 'copy_in|copy_out|EFAULT' os/src/syscall.rs os/src/task.rs
```

预期坏范围返回 `USER cross-page valid=2 invalid=-14`，之后用户直接读内核页出现 cause=13，peer 仍完成，最后 `RESULT T09 complete`。这里只把 EFAULT 当 syscall 参数错误；页异常 cause=13 是另一条 CPU 权限路径。

## 逐页画范围

先从实际 protect 源码抄下 start 与 len，计算不含末尾的 end。失败输入 `0x400ffe,4` 跨 `0x401000`：前两字节位于实验专用 RW 页 `0x400000`，后两字节位于未映射的 `0x401000` 页。起点合法而后页非法，所以只检查起点的实现会漏掉本例。成功输入 `0x7fcfff,2` 跨两页 RW 用户栈，输出 OK 并返回 2，说明实现也接受合法跨页范围。实验页只在 protect 的 T09 场景加入。

用源码回答：起点所在页有效而后续页没有映射，`valid` 在哪里拒绝？定位 `while at < end`，每轮查询 page、检查 U 与 R/W，再推进到下一个页边界。地址求和先 `checked_add`，否则溢出的 end 可能错误地落回低地址。

记录表应包含实际 start/len/end、每一页是否映射、读取/写回需要的权限、错误码、出错后继续的程序。不要把 cross-page 文字当作自动覆盖所有跨页情形。本版同时运行有效跨页与首有效末无效两项，并断言返回值。

解释题：为什么 waitpid 状态指针要求 W，而 write 的文本指针要求 R？write 把用户内容读入内核，wait 把结果写回用户；方向由数据流决定。参考 [solution.md](solution.md)。

讲给老师：“验证对象是完整半开区间，不是一个起始指针。循环逐页检查映射与方向对应的权限，溢出单独拒绝。坏参数返回错误，用户直接非法读产生页异常，两类日志分开记录。”

## 恢复

```sh
git diff --exit-code
cd "$REPO_DIR"
git worktree remove ../mini-os-L11
```
