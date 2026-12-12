# 离线镜像结构检查

MiniOS 的 `fs-pack` 可只读检查固定的 32 MiB easy-fs 镜像，也可检查已完成恢复的 34 MiB [日志盘](storage-journal.md)。两种布局使用相同命令。

```sh
cargo run --locked -p fs-pack --release -- /path/to/stopped-image.img --check
```

命令成功时打印分配 inode 数及被引用的数据/索引块数，退出 0；发现损坏时打印
`check:` 原因并退出 1。路径必须是普通文件，不能是符号链接或设备。
`--check` 不接受应用目录、`--force` 或 `--update`，不会格式化、回收或修改镜像。
先停止对该镜像的写入，或检查停止写入后取得的副本；独立检查命令不锁住正在运行的 QEMU。

## 为什么先读取字节

磁盘内容不能直接当作可信 Rust 对象。现有 easy-fs inode 包含枚举类型，损坏的类型字段
不能先转成 `&DiskInode` 再检查。Rust 的枚举表示需要合法判别值，结构字段也需有效，
见 [Rust Reference 的无效值规则](https://doc.rust-lang.org/reference/behavior-considered-undefined.html#invalid-values)。
检查器用 little-endian 整数解码普通字节，在 typed easy-fs 访问前检查所有 inode 槽的类型；
包括当前空闲、但随后可能分配并初始化的槽。

检查器位于 `tools/fs-pack/src/check.rs`，只用于宿主离线工具，没有进入内核或改变 ABI。
它依赖项目当前固定布局：512 字节块、4096 个 128 字节 inode、32 字节目录项，
28 个直接块、128 项一级索引及 128×128 项二级索引。其他布局明确拒绝，不猜测格式版本。

## 检查范围

1. 精确镜像长度及六个头部字段；全部 inode 类型表示。
2. 已分配 inode 的长度、目录项对齐、必需块指针及未使用指针为零。
3. 数据和索引块必须落在数据区、位图已占用，并且每块只能有一个所有者。
4. 位图占用集合必须等于所有 inode 引用的块集合，避免未被引用的占用块。
5. 根 inode 为目录；名称有效且不重复；目录引用已分配 inode；
   非根目录首项 `..` 与实际父目录一致；排除循环、多名称引用及不可达的已分配 inode。

遍历受固定镜像容量、inode 数与索引容量限制。检查时不会调用 easy-fs 的原始结构转换，
也不会根据损坏的文件长度无限分配。普通文件内容按不透明字节处理。

`fs-pack IMAGE APP_DIR --update` 在创建独占临时副本后，检查该同一文件句柄，
然后才调用 easy-fs 挂载、计算应用配额并更新。检查失败由原有事务守卫删除临时副本，
原镜像不被替换。成功更新仍遵守原有名称冲突、全树配额、源文件变化检查与同步规则。

## 可重复的损坏实验

先构建普通应用，然后只使用临时目录中的新镜像：

```sh
make build CASE=shell
scratch=$(mktemp -d)
python3 scripts/fs_image.py --image "$scratch/check.img" --apps build/fs-apps
cargo run --locked -p fs-pack --release -- "$scratch/check.img" --check
python3 - "$scratch/check.img" <<'PY'
from pathlib import Path
import sys
p = Path(sys.argv[1])
b = bytearray(p.read_bytes())
bit = 64493
offset = 1026 * 512 + bit // 8
assert not b[offset] & (1 << (bit % 8)), 'choose an unused temporary fixture'
b[offset] |= 1 << (bit % 8)
p.write_bytes(b)
PY
cargo run --locked -p fs-pack --release -- "$scratch/check.img" --check
```

最后一条命令预期失败，提示 `check: bitmap`，表示一个占用块没有所有者。
这是手动构造的测试损坏，不是正常操作导致泄漏的证据。请保留失败输出及镜像摘要；
实验只改临时镜像，不把命令路径替换成自己的手动数据磁盘。

正式回归位于 `tools/fs-pack/tests/update.rs`，覆盖损坏拒绝、镜像字节保持、
直接/两级间接块、分层目录和原有更新行为，执行：

```sh
cargo test --locked -p fs-pack --test update -- --test-threads=1
```

## 不能据此得出的结论

结构一致不等于文件内容正确，普通数据位翻转没有校验和就不会被识别。
检查器不是全局配额验证器，更新工具继续单独检查 MiniOS 的应用/目录配额。
已删除但仍打开的文件若在异常关机时遗留，会被报告为不可达 inode；工具不会猜测并回收它。
普通盘没有日志。日志盘须先通过卷头和干净状态检查，检查器直接拒绝存在待重放事务或遗留孤儿的卷。离线工具只向[共享日志解码器](../../easy-fs/src/journal.rs)提供扇区读取函数。它会区分已提交的扇区、失去进程引用的 inode 和损坏的记录。重放和回收由 ArceOS 的可写挂载处理。

原始 32 MiB 检查器的证据见[开发记录](../iterations/2026-10-22-fs-image-check.md)。
