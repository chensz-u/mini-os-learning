# L10：相同虚拟地址，各自保留自己的值

问题：两个程序使用同一地址时，怎样证明其存储没有混在一起？前置为第 14—16 章，基线为 M3 `lesson-21`。本项为运行与源码观察，不修改源码。

## 准备、预测与运行

在 Linux 仓库根目录执行。先预测：若两个进程的 `0x7fc000` 指向同一个物理页，后写入的值会怎样影响另一进程？然后建立独立 worktree。

```sh
REPO_DIR="$(pwd)"
git status --short
git tag --list lesson-21
git worktree add --detach ../mini-os-L10 lesson-21
cd ../mini-os-L10
make doctor
make test CASE=T08
cat tests/logs/T08.log
cat user/src/bin/isolate_a.rs
cat user/src/bin/isolate_b.rs
grep -nE 'root|add_page|clone_eager|activate' os/src/mm.rs
```

预期 A 读回 111，B 读回 222，随后 `RESULT T08 complete`。每个程序先用 volatile 写入同一 VA，yield 五次，再重读并断言。因此证据不能只记两句打印，需把写入、切换、重读三处源码与日志对应起来。

## 记录与解释题

记录 A/B 的 VA、写值、读值、让出次数；再记录 `Memory::new` 各分配一个根、`add_page` 各申请 Frame 的源码位置。不需要填凭空猜出的物理地址。按第 15 章算出 VA 的三级索引 `[0,3,508]` 和偏移 0，解释索引相同为何仍不同页。

解释题：单核只让一个进程同时运行，为什么仍需要独立内存？单核只串行执行指令，上一进程存储的数据不会因为切换自动消失；共享同页仍会相互覆盖。将答案与自己的预测对照，参考 [solution.md](solution.md)。

讲给老师：“A、B 在相同 VA 写不同数据，在让出 CPU 后仍读回各自的值。原因是根页表不同，用户物理页也分别分配；不是因为一次只有一个进程运行。”

## 恢复

```sh
git diff --exit-code
cd "$REPO_DIR"
git worktree remove ../mini-os-L10
```

若存在自己的修改，先保留它们再移除 worktree；不使用强制清理。
