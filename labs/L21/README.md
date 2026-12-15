# L21　让两个进程轮流使用一页内存

父进程送出数字 1 到 32，子进程逐个返回平方。两边共用一个存放数字的位置。如果子进程刚检查完条件，父进程就发出通知，子进程会不会错过这次通知，一直睡下去？

在 [ArceOS 环境](../../migration/arceos/README.md)中完成这个实验。使用普通无盘 Shell，不需要创建镜像。参考实现的基线是 `e2032c61b2c58fddc931f96dc6b56f4bfe1ece09`。请在包含本实验的版本上练习。

## 准备练习副本

在 Linux 或 WSL 的仓库根目录执行。先确认 `git status` 对目标文件没有输出。若已有编辑，请换到单独的练习副本。

```sh
src=user/src/bin/vmstat/relay.rs
git status --short -- "$src"
git apply --check labs/L21/starter.patch
git apply labs/L21/starter.patch
python3 migration/arceos/shell.py --check
```

[练习补丁](starter.patch)只挖去 `publish` 和 `receive` 两个方法。第一次验收应在 `vmstat relay` 失败。打开 `build/arceos/shell-serial.log`，能看到 `vmstat relay: -38 (ENOSYS)` 和阶段退出码 1。这里的 `ENOSYS` 来自练习代码。

## 交接规则

共享页开头是两个对齐的 `AtomicU32`。`phase` 初始为 0，`payload` 存放本次请求或回复。只允许一条在途请求。父进程未取走回复前不能发送下一个数字。

| 阶段 | 谁写 | `payload` | 读者等待的 `phase` |
| --- | --- | --- | --- |
| 第一次请求 | 父 | 1 | 1 |
| 第一次回复 | 子 | 1 | 2 |
| 第二次请求 | 父 | 2 | 3 |
| 第二次回复 | 子 | 4 | 4 |
| 最后一次回复 | 子 | 1024 | 64 |

1. 实现 `publish`。先写 `payload`，再以 `Release` 发布阶段，最后调用 `wake_word(self.address(), 1)`。负数是错误。若返回 0，解释为什么接收方仍能看到数据。
2. 实现 `receive`。用 `Acquire` 读取阶段。等于目标时读取数据，只落后一步时用刚读到的值调用 `wait_word`。其他阶段表示协议有误，返回 `EIO`。不能用忙等、固定等待或逐轮 `yield` 代替阻塞。
3. 唤醒或 `EAGAIN` 后重新读取阶段。收到 `EPIPE` 时，最后的回复可能已经写完。检查一次阶段，缺少目标回复才返回错误。其他错误原样返回。

## 在目标系统验证

```sh
python3 migration/arceos/shell.py --check
python3 migration/arceos/io_audit.py --case ipc
```

第一条检查真实子任务、退出状态和结果的顺序。也可在 `make arceos` 中输入 `vmstat share` 和 `vmstat relay`。最后应看到以下结果。

```text
vmstat relay rounds=32 phase=64 sum=11440 released=1
```

第二条使用临时盘。在 `build/arceos/io-audit-ipc.log` 找到 `batch=2`、`still-blocked=1` 和 `waiter=-32 ack=R`。用[内核等待代码](../../migration/arceos/src/process/word.rs)解释以下问题。

- 为什么比较与登记之间不能运行另一个用户进程？登记完成、真正入队之前发生唤醒会怎样？
- 为什么只比较虚拟地址不足以区分解除后重建的映射？同一个共享对象里相邻的字又靠什么区分？
- 新程序必须收到管道中的 `R` 才能退出。由此能判断旧映射在什么时候释放吗？

## 取回参考实现

[参考实现](../../user/src/bin/vmstat/relay.rs)随仓库提供。尚未改动练习骨架时可以用 `git apply -R labs/L21/starter.patch` 撤销。已写过代码时，先将答案留在原处，再把参考实现导出到临时文件比较。

```sh
answer=$(mktemp)
git show "HEAD:$src" > "$answer"
diff -u "$src" "$answer"
```

要恢复参考实现时，先保存自己的答案，确认只替换这个练习文件，再执行 `cp "$answer" "$src"`。验收能确认这组交接在单核系统上的结果，不能证明多核内存序实现正确。
