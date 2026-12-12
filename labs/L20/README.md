# L20　在日志重放途中再次停机

两次 `mkdir lesson` 都向用户返回 `EIO`。一次重启后目录不存在，另一次目录却出现了。先实现重放计划，再用真实 QEMU 的写入顺序解释差异。

本实验接续 [L19 块归属检查](../L19/README.md)。磁盘协议基线为 `2358ec4f374e28be14d027a4bb6e7431b8da50e4`。使用包含本实验的当前分支，其中多了离线诊断和两次运行中写错的记录。第一部分只需 Python 3，第二部分需要 [ArceOS 环境](../../migration/arceos/README.md)。

## 🧩 先自己写

在仓库根目录执行。保留同一个终端，后面的命令仍会用到 `$practice`。

```sh
practice=$(mktemp -d)
cp labs/L20/starter.py "$practice/plan.py"
python3 labs/L20/check.py "$practice/plan.py"
```

第一次运行会报告 `NotImplementedError`。只编辑临时目录里的 `plan.py`。函数只接收内存中的数据，没有文件名，不能读写磁盘。

| `plan` 参数 | 约定 |
| --- | --- |
| `count` | `None` 表示提交标记已清零。整数表示从提交头解出的记录数 |
| `targets` | 按日志顺序排列的目标物理扇区号列表。数据和目标按位置配对 |
| `checksum_ok` | 整批记录的校验是否通过。没有提交标记时无须检查 |
| `read_only` | 本次挂载是否只读 |

返回操作列表或整数错误码。按照挂载时的判断顺序实现。

1. 标记已清零时返回空列表。日志区里可能还留有旧数据。
2. 记录数必须在 1—2304 范围内，否则返回 `-5`。数量合法而挂载只读时，返回 `-30`，无需继续读数据。
3. 可写挂载先检查整批记录。数量必须与列表长度一致，校验通过，目标不能重复。只允许扇区 0 和 4097—69631。任何一项失败都返回 `-5`，不能先执行部分计划。
4. 用扇区号表示写入对应记录的完整内容，保持原顺序。用 `'flush'` 表示让已发出的写入持久化，用 `'clear'` 表示清除扇区 1 的标记。安排这两类操作，使任一步后再次停机都能恢复，结束后日志可以复用。不得改动输入列表。

重新运行 `check.py`。7 项测试中，最后一项会在计划的每一步后模拟停机，丢弃尚未刷新的写入，再重新规划。想重置练习时，把原 `starter.py` 复制到新的临时目录。需要对照时再打开[参考实现](solution.py)。

## 🔬 与实际重启比对

```sh
make arceos-recovery
python3 labs/L20/observe.py "$practice/plan.py" build/arceos/journal-result.json
```

若已保存本版的完整 `journal/` 归档，可直接传入其中的 `journal-result.json`。同目录要保留原始串口日志。[对照脚本](observe.py)读取测试记录中的扇区顺序，按镜像摘要关联前后两次启动，并核对串口摘要和实际重放数或错误码。它不读取镜像，不启动 QEMU。请只运行自己编写或信任的 Python 答案。

| 两次启动 | 先猜测，再观察 |
| --- | --- |
| `precommit → old` | 日志已有内容时为什么仍然不重放？ |
| `checkpoint → dirty-ro` | 为什么只读启动不直接读取原位置？ |
| `checkpoint → bad-payload` | 只改变副本中一个数据字节，挂载错误怎样变化？ |
| `replay → new` | 同一扇区写两次，会把目录创建两遍吗？ |
| `orphan → reclaim` | 为什么扇区 0 是合法目标，4096 却不允许？ |
| `error-marker → retry-old` | `mkdir` 失败后为何可以重新创建目录？ |
| `error-install → retry-new` | 同样的 `EIO`，为什么重启后可以直接 `cd lesson`？ |

## 📝 交付与自检

交付 `plan.py`、测试输出和七组对照。任选一次已提交的记录，画出“数据已写，尚未刷新”和“数据已刷新，提交标记尚在”两种停机状态。解释各自的重启行为，以及把清除标记提前一个刷新点会丢失什么。

计划中的刷新顺序由宿主模型检验。真实串口能证实重放数量、错误与最终状态，无法逐条显示设备实际持久化的时刻。运行器完成后自动回收临时磁盘。不要对自己的数据盘做强停实验。

[卷布局和假设](../../docs/design/storage-journal.md) · [Rust 日志实现](../../easy-fs/src/journal.rs) · [原始验收入口](../../migration/arceos/journal_acceptance.py)
