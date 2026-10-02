# L12：fork 后，父子从同一处继续

问题：一次 syscall 怎样在两份进程里出现不同返回值？前置为第 17 章，基线为 M3 `lesson-21`。本项为实际生命周期运行与源码追踪。

## 准备、预测与运行

预测父会得到什么、子会得到什么；再预测子把继承的 55 改成 99 后，父 wait 完读到什么。

```sh
REPO_DIR="$(pwd)"
git status --short
git tag --list lesson-21
git worktree add --detach ../mini-os-L12 lesson-21
cd ../mini-os-L12
make test CASE=T10
cat tests/logs/T10.log
cat user/src/bin/lifecycle.rs
cat user/src/bin/exec_child.rs
grep -nE 'pc \+=|EXEC|dispatch' os/src/trap.rs
grep -nE 'fork_current|x\[10\]|clone_eager|parent:' os/src/task.rs
grep -nE 'clone_eager|copy_nonoverlapping' os/src/mm.rs
```

预期六次 child fork=0 与 exec child exit=23，父最终输出 status=23、rounds=6，T10 完成。父得到正 PID、子继承 55、父仍 55 由程序 assert 验证，不伪造没有打印的 PID 数字。

## 把两条执行线写出来

画父线：fork→正子 PID→wait→状态 23→自身数据 55。画子线：fork→0→读继承 55→写 99→exec_child→exit 23。标出两条线共同的 ecall 后 PC；trap 在 fork 之前前移 PC，所以子恢复时不会重复执行 fork 的 ecall。

解释成功 exec：内核返回值 0 只供 trap handler 判断要恢复新 Context；旧调用者不再顺着旧栈返回。用户源码中 exec 后的 `return 99` 是失败兜底；若执行它，wait 的 23 断言就失败。

解释题：fork 复制 Context 就够了吗？不够，还必须复制用户页并保持各自所有权，否则子数据写入会影响父或被错误释放。阅读 [solution.md](solution.md)，用日志与 assert 指向证据。

讲给老师：“父子现场源自同一份已前移的 PC，a0 分别写子 PID 和零。用户页逐页复制，所以子写 99 后父仍 55。子 exec 成功进入新程序，并以 23 结束。”

## 恢复

```sh
git diff --exit-code
cd "$REPO_DIR"
git worktree remove ../mini-os-L12
```
