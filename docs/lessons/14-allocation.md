# 14：内核怎样分配内存

本章回答：`Vec` 的堆对象和用户程序的一页内存有什么不同？前置为第 01—03、11—13 章，使用 M3 `lesson-14` / `v0.3.0`。14—21 章共用 M3 最终快照；标签存在情况先用 `git tag --list` 核对。运行命令均在 Linux/WSL2 的仓库根目录执行。

## 先把三种空间分清

启动栈承接当前内核函数的调用；堆为运行时创建的 `Vec`、文件对象等提供不同大小的存储；物理页则是按 4096 字节对齐、按页管理的实际内存。本项目没有把全部 128 MiB RAM 交给分配器：[mm.rs](../../os/src/mm.rs) 在内核静态区保留 8 MiB、页对齐的 `HEAP_SPACE`，由 `buddy_system_allocator` 管理。这样堆不会和固件、内核代码或启动栈重叠，代价是用户程序与内核对象共同受这 8 MiB 容量限制。

`Frame::new` 向同一堆申请大小与对齐均为 4096 的清零块，用 `Frame` 包装地址。分配失败返回 `Err`，不会返回重复地址；剩余预算低于 64 KiB 加一页时先拒绝，为普通内核对象保留余量。包装对象的 `Drop` 用同一个 `Layout` 释放并减少 `FRAMES`。这里的“物理页分配器”是堆上的页大小分配及所有权封装，并非另有一套覆盖全部 RAM 的位图分配器。

`Memory` 拥有两组 `Frame`：`tables` 保存页表页，`pages` 保存用户代码、数据和栈页。它们释放时按 Rust 所有权规则逐项调用 `Drop`。`frame_count()` 数的是仍由 `Frame` 管理的页，不含 `Vec` 容量、文件缓存等普通堆对象，也不是剩余物理 RAM 的数量。

## 按日志观察资源生命周期

```sh
make doctor
make test CASE=T10
cat tests/logs/T10.log
grep -nE 'HEAP_SPACE|Frame|Drop|frame_count|clone_eager' os/src/mm.rs
```

T10 执行六轮 fork、exec、wait，每轮回收后应出现 `[resource] baseline restored frames=...`，最终有 `USER parent status=23 rounds=6`、`[resource] all frames reclaimed` 和 `RESULT T10 complete`。基线是父进程仍运行时的页数，所以每轮恢复的数不要求为零；最后所有用户任务结束才检查零页。把日志中的实际数记下来，不把另一份构建的页数当常量。

仅看最后的完成标记不够。要同时看六次恢复、父进程成功检查退出码和最后零页断言；宿主纯逻辑测试也不能代替这段真实裸机分配路径。

## 失败、回收与小实验

完成 [L09：页分配耗尽与回收](../../labs/L09/README.md)，观察有限页分配怎样明确拒绝、怎样释放后重新申请。再完成 [L13](../../labs/L13/README.md)，把“子进程退出释放页”与“父进程 wait 收走退出记录”分别定位。普通 `Vec` 扩容耗尽仍可能走分配失败处理；本章的受控页耗尽实验不宣称验证了所有内核对象的低内存恢复。

解释题：为什么只减少一个计数器还不算释放？因为计数是证据之一，释放还必须把相同地址与布局交回实际分配器；反过来，只释放存储而不撤销所有权也会产生重复释放。对照 `Frame::drop` 说明这两个动作的关系。

讲给老师：“内核先保留一块有限堆。页分配从这块堆取对齐的清零块，并让 Frame 对象拥有它。地址空间销毁时自动归还页；T10 每轮检查父进程基线恢复，最后检查所有用户页和页表页回收。”

实现与权限布局见[内存设计](../design/memory.md)。概念延伸见 [rCore 第四章](https://rcore-os.cn/rCore-Tutorial-Book-v3/chapter4/index.html)；本项目的 8 MiB 堆和页所有权布局以源码为准。

[上一章](13-timer-preemption.md) · [下一章](15-address-translation.md) · [返回索引](../index.md)
