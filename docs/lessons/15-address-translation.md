# 15：程序的地址为什么要翻译

本章回答：程序里的 `0x7fc000` 为什么不直接代表同一块 RAM？前置为第 14 章、二进制位运算与数组索引，使用 M3 `lesson-15` / `v0.3.0`。先在仓库根目录核对标签；命令在 Linux/WSL2 终端执行。

## 一条地址拆成四部分

程序产生的是虚拟地址，CPU 根据 `satp` 指定的页表查到物理页后，再加页内偏移。Sv39 的普通 4 KiB 页使用三层索引，每层 9 位，最后 12 位是页内偏移。页表一页有 512 项，每项 8 字节，因此正好也是 4096 字节。[RISC-V 特权规范](https://docs.riscv.org/reference/isa/priv/supervisor.html)定义这种翻译和权限检查。

先只做地址拆分，不需要猜物理页：

```sh
python3 -c 'a=0x7fc000; print("VPN2/1/0 =", [(a >> (12 + 9*i)) & 511 for i in (2,1,0)], "offset =", a & 4095)'
make build CASE=T08
riscv64-linux-gnu-readelf -l target/riscv64gc-unknown-none-elf/release/isolate_a
make test CASE=T08
cat tests/logs/T08.log
```

拆分结果应为 `[0, 3, 508]`、偏移 0。`readelf` 中用户 LOAD 段位于低虚拟地址，Flags 反映 RX、R、RW；用户栈由内核另行分配，不是 ELF 的 LOAD 段。若设置了 `CARGO_TARGET_DIR`，用该目录替代命令里的 `target/`。

## 页表里的地址与权限

[mm.rs](../../os/src/mm.rs) 的 `map` 从根页表向下查两层。非叶项只保存下一级物理页号与 V 位；叶项保存最终页号和 R/W/X/U 权限，编码使用 `(pa >> 12) << 10`。`add_page` 申请新的物理页，再把它映射到指定虚拟地址。`Memory` 还保留 `UserPage { va, frame, flags }`，供内核明确检查与翻译用户缓冲区。

用户代码按 ELF 段分别映射 RX、R 或 RW，U=1；四页用户栈 `0x7fc000..0x800000` 为 RW、U=1。范围上界不包含最后地址。内核 RAM 区在每个根页表第 2 项使用对齐的 1 GiB 恒等叶映射，从 `0x80000000` 起，RWX、U=0；设备映射也不设 U。内核映射是便于教学的粗粒度保护，不是内核代码 W^X。

`activate` 写入 Sv39 模式和根物理页号，再执行 `sfence.vma`。它不是把整个页表拷进 CPU，而是告诉 CPU 下一次应从哪里查；刷新避免继续使用旧翻译。`from_elf` 在准备执行代码后执行 `fence.i`，这与地址翻译缓存刷新作用不同。

## Trap 为什么仍然走得通

用户触发 trap 的最初汇编仍在当前用户页表下执行；共同的 U=0 恒等映射让 S 态访问内核入口和启动栈。进入 Rust 后切到 Bare，内核按物理地址工作。返回用户前选择目标地址空间并刷新，恢复现场后 `sret`。因此内核不能把 `0x7fc000` 当物理指针直接解引用，它必须查当前进程的页描述后访问实际存储。

完成 [L10](../../labs/L10/README.md)：同一虚拟地址各存 111、222，说明映射由进程自己的根页表决定。阅读顺序为 `Memory::new` → `map` → `add_page` → `activate`，再对照 [trap.rs](../../os/src/trap.rs) 的 `bare` 与 [task.rs](../../os/src/task.rs) 的 `activate`。本章没有要求修改权限后碰运气启动。

讲给老师：“虚拟地址的索引相同，但查表的根不同，所以查到不同物理页。页表还决定谁有读写执行权限。切换进程要切换根并刷新旧翻译；内核访问用户参数要显式翻译。”

[上一章](14-allocation.md) · [下一章](16-memory-isolation.md) · [内存设计](../design/memory.md) · [返回索引](../index.md)
