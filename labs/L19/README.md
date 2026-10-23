# L19：位图与块归属一致性

前置：第 14—16 章、集合和循环。实际工具的固定源码基线为
`3e77d988934e6760ad9fcf2e546c3301cd8e1823`，其中 `fs-pack --check`
已经实现。实验脚本来自当前 `labs/L19`，复制到练习目录使用，不改历史标签。
目标是自己实现块归属检查的核心关系，再观察真实镜像的对应错误。
不要求写完整磁盘解析器，也不在本实验中自动修复坏盘。

## 先实现，再解释

在仓库根目录的 Linux/WSL 终端执行：

```sh
LAB_DIR="$(pwd)/labs/L19"
PRACTICE="$(mktemp -d /tmp/minios-L19-practice-XXXXXX)"
cp "$LAB_DIR/starter.py" "$PRACTICE/ownership.py"
python3 "$LAB_DIR/check.py" "$PRACTICE/ownership.py"
```

starter 应退出 1：8 个测试中 5 个失败；这不是环境异常。
编辑练习目录的 `ownership.py`，只实现 `check_ownership`，不要改验收用例。
输入 `start,count` 描述半开区间 `[start,start+count)`；`allocated` 是位图中
已分配块的**绝对块号集合**，`claims` 是所有数据和索引指针引用的绝对块号列表。
假定输入都是整数、count 非负且 allocated 在区间内；这是一份已解析数据的
算法实验，不是面对不可信字节的解析器。

返回四类排序、去重后的块号列表，且不改输入：

| 键 | 要回答的问题 |
| --- | --- |
| `range` | 哪些指针超出数据区间？上界也不合法 |
| `free_reference` | 哪些合法范围内的指针指向位图中的空闲块？ |
| `duplicate` | 哪些合法范围内的块被引用超过一次？ |
| `unowned` | 哪些位图已分配块没有任何合法引用？ |

同一块可以属于多个错误类别，如空闲块被引用两次；范围外指针只计 range。
特别注意：先把 claims 转成集合，会丢掉重复引用证据。索引表本身也是已分配块，
不能只数最终文件数据页。

完成后重跑同一命令，应 8/8 通过且退出 0。卡住时参阅
[参考实现](solution.py)，或单独执行下面的命令对照，不覆盖自己的代码：

```sh
python3 "$LAB_DIR/check.py" "$LAB_DIR/solution.py"
```

## 用真实工具观察临时镜像

这一步独立于 Python 解答，证明现有磁盘工具中的对应现象，并不证明学生
已实现完整 `fs-pack`。保留上面两个变量，然后创建固定历史源码副本：

```sh
git clone --no-hardlinks --no-checkout . "$PRACTICE/source"
git -C "$PRACTICE/source" checkout --detach 3e77d988934e6760ad9fcf2e546c3301cd8e1823
cd "$PRACTICE/source"
export CARGO_TARGET_DIR="$PRACTICE/target" CARGO_BUILD_JOBS=1
nice -n 19 cargo build --locked -p fs-pack --release
nice -n 19 python3 "$LAB_DIR/observe.py" --fs-pack "$CARGO_TARGET_DIR/release/fs-pack"
```

`observe.py` 只接受工具路径，不接受用户磁盘路径。它创建一次性 32 MiB
镜像和三份损坏副本，结束后自动清理；输出每次检查的命令、退出码、诊断和
检查前后 SHA256。干净镜像应退出 0，三种损坏副本应退出 1，四次检查的前后
哈希均相等。fixture 只含供打包器接受的 ELF 头，不是可启动应用，**不要启动
这些镜像，也不要把损坏镜像交给内核挂载或更新**。

观察者将一个空闲位改成已分配、将根目录数据块改为空闲、让子文件指针重复
引用根目录块。真实扫描器遇到第一个错误就返回；Python 小实验则汇总全部
关系错误。两者输出策略不同，但检查的是相同约束。

## 独立验收与试用记录

口述或写出：位图位为 1 为什么不等于“有文件正在使用”？为何空闲引用与
无主分配方向相反？重复块能否按“最后一次引用”保留？为什么检查前后哈希
相同只说明前后内容一致，不能单独证明未发生写入，更不能证明突然断电恢复？关联
[实际检查器设计](../../docs/design/offline-image-check.md)中的额外要求：
原始枚举表示、目录父关系、重复名称和可达性都超出本实验算法范围。

试用表记录首次运行耗时、独立实现耗时、卡点、求助次数，以及上述问题能否
不用参考答案解释。先保存初次实现，再看参考解答。当前只准备了试用方案，
没有外部学生参与证据，不声称教学效果已验证。
