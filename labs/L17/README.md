# L17：资源有上限，用满后能恢复

前置为第 09、17、19 章；基线 `v0.4.0`。先观察进程槽与 fd 回收，再给一次系统调用补上限额。

在 Linux 原仓库根执行：

```sh
LAB_DIR="$(pwd)/labs/L17"
WORK_DIR="$(pwd)/../mini-os-L17"
git worktree add --detach "$WORK_DIR" v0.4.0
cd "$WORK_DIR"
make test CASE=T13
git apply --check "$LAB_DIR/starter.patch"
git apply "$LAB_DIR/starter.patch"
make test CASE=T13
```

基线日志应含 `tasks=8`、`reaped=7`、`fds=13`、`reuse=ok`，最后零 Frame。starter 去掉终端 write 的请求上限，第二次测试应在超限请求的返回值断言处失败。记录 EAGAIN=-11、EMFILE=-24、超限 EINVAL=-22，以及实际错误返回。

在 `os/src/syscall.rs` 的 WRITE 入口补检查：长度大于 65536 时返回 EINVAL；通过后才检查 fd、用户范围和复制输出。T13 用长度 65537 及空指针同时触发两个问题，因此这个断言还检验错误检查的约定顺序。它没有实际输出 64 KiB 来测延迟。

为什么 Zombie 也占槽？退出释放用户页，但父还未 wait 时需要保留退出结果。为什么 close 后 fd 能重用？描述符表该项被清空，与文件是否还存在是两件事。

从未经手改的 starter 状态恢复参考实现：

```sh
git apply --check "$LAB_DIR/solution.patch"
git apply "$LAB_DIR/solution.patch"
make test CASE=T13
git diff --exit-code
```

自己修改过时先保留 diff、核对 [solution.md](solution.md)。回到原仓库后移除干净练习目录；不强制删除未保存的修改。
