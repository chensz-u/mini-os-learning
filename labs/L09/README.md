# L09：受控页分配耗尽与回收

问题：有限资源用尽怎样拒绝，释放后又怎样归还？前置为第 14 章，基线为 M3 `lesson-21`。本项运行内核中的受控自检，不改全局工具链，也不耗尽宿主机内存。

## 准备与运行

```sh
REPO_DIR="$(pwd)"
git status --short
git tag --list lesson-21
git worktree add --detach ../mini-os-L09 lesson-21
cd ../mini-os-L09
make test CASE=T08
cat tests/logs/T08.log
grep -nE '64 \* 1024|Frame|self_test|reused|recovered' os/src/mm.rs
grep -nE 'self_test' os/src/main.rs
```

T08 在装载用户地址空间前调用 `mm::self_test`。先申请一页，释放，再申请并断言同一地址重用；随后持有越来越多页，逐项检查没有地址重复，直至 `Frame::new` 返回 Err。日志应有 `[mm] exhausted frames=...`、`[mm] recovered frames=0`，之后 A/B 隔离场景仍运行至 T08 complete。

## 耗尽的含义

页来自内核保留的 8 MiB 堆。Frame::new 在剩余预算低于 64 KiB 加一页时拒绝申请，给其他内核对象保留余量；因此这是“受控页分配预算耗尽”，不是把全部堆和 128 MiB RAM 都占满。实际页数受构建、已分配对象与对齐影响，不固定为 2048。

记录拒绝前持有的页数、释放后 Frame 计数、重复地址检查和重用 assert 的位置。解释 Drop 如何使用相同地址与 Layout 归还页；单独减计数不等于回收，单独释放而保留所有权又可能重复释放。

解释题：为什么 Vec 的存储也要预留？自检须保存已申请的 Frame 以维持占用，若记录表本身在低内存时不断扩容，可能先耗掉堆而无法观察受控 Err。这里先 `try_reserve_exact(2048)`，再申请页；普通对象的全部 OOM 路径仍不是这个实验的覆盖范围。

讲给老师：“实验把页持有到预算守卫拒绝，检查没有重复分配；释放后统计回零，随后正常用户装载还能继续。它验证了当前页封装的受控耗尽、Drop 回收与地址重用。”参考 [solution.md](solution.md)。

## 恢复

自检自动释放所有测试页，不保留故障内存。

```sh
git diff --exit-code
cd "$REPO_DIR"
git worktree remove ../mini-os-L09
```
