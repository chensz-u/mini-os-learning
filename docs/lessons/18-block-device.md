# 18：磁盘先按块读写

本章回答：文件名出现以前，驱动真正读写的是什么？前置为第 14—17 章与[环境说明](../environment.md)，使用 M3 `lesson-18` / `v0.3.0`。所有命令在 Linux/WSL2 仓库根目录执行，只操作项目专用 raw 映像。

## 三层对象不要混在一起

`build/fs.img` 是宿主 Linux 上的普通文件。QEMU 把它作为一个 VirtIO 块设备呈现给模拟机；内核驱动看到块编号与固定长度缓冲区，不认识宿主路径。easy-fs 再把块解释为目录项、inode、位图和文件内容。写用户文件最终会改变宿主这个映像，但不是直接打开宿主同名文件。

[run.py](../../scripts/run.py) 加入 `-drive ... format=raw,cache=writethrough` 和 `virtio-blk-device`，为 QEMU 4.2.1 使用 legacy MMIO。设备可能落在八个 MMIO 槽的最后一个，所以 本课快照的 `fs.rs`（当前分支见 [fs_device.rs](../../os/src/fs_device.rs)）扫描 `0x10001000..0x10008000`，按 magic 与块设备 ID 选定它，不能假设第一个地址必有磁盘。

## 驱动怎样完成请求

项目直接使用 `virtio-drivers 0.1.0`，通过队列提交请求并轮询完成。`IdentityHal` 从恒等映射的内核堆申请对齐 DMA 存储，物理与内核虚拟地址相同；DMA 归还使用匹配页数。设备读写在 Mutex 内串行执行，内核中断关闭。轮询与 SBI 时钟是不同机制，本阶段没有做中断驱动的磁盘调度。

easy-fs 的 `BlockDevice` 适配器要求 512 字节缓冲区，磁盘限定 65536 块，也就是 32 MiB。挂载前读取第 0 块并校验本项目打包器的固定布局，再打开文件系统。驱动错误当前升级为内核错误，不提供坏盘或任意损坏映像恢复。

## 运行与块观察

```sh
make doctor
make test CASE=T11
cat tests/logs/T11-boot1.log
cat tests/logs/T11-boot2.log
od -An -tx4 -N24 build/test-T11.img
```

第 0 块的前六个小端 u32 对应 magic、总块数、inode 位图块数、inode 区块数、数据位图块数、数据区块数；当前十六进制值为 `3b800001 00010000 00000001 00000400 00000010 0000fbee`。命令只读映像，不手工写超级块。两次日志应有 `[fs] mounted image`，随后分别写文件和读相同内容；这条路径同时经过块驱动和文件系统。

手动体验用 `make run`，首次缺少 `build/fs.img` 时自动创建，已有映像保留。单独创建用 `make fs-image`，已有文件时应拒绝；更新映像中的程序须先构建，再显式执行 `python3 scripts/fs_image.py --apps build/fs-apps --force`。这会清空该项目映像的已有文件，先保留需要的数据。

## 刷新与动手

驱动版本没有块 FLUSH API。close、exit、shutdown 调用 easy-fs 缓存刷新，将脏块写到驱动；QEMU 配置 writethrough，T11 检查正常 shutdown 后相同映像可读。没有日志或断电恢复，不能将这种持久性解释为突然断电也不丢数据。

完成 [L14](../../labs/L14/README.md)，记录同映像两次启动。解释题：只读内存里的同一个缓冲区为什么不足以验证驱动写盘？必须结束第一次模拟机，再从同一映像挂载读取，才跨过内存生存期。

讲给老师：“驱动按块读写，文件系统负责名字和元数据。T11 先正常写和刷新，关机后再挂载同一映像读，验证的是这套固定设备组合的正常关闭持久性。”

[上一章](17-process-lifecycle.md) · [下一章](19-files-and-descriptors.md) · [文件设计](../design/files.md) · [返回索引](../index.md)
