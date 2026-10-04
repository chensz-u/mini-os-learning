# M3 内存与地址空间设计

本页保留 v0.4 / `v0.3.0` / `lesson-14`—`lesson-21` 的历史机制说明。当前本地 v0.5 的 COW 与按需堆见[专门设计](cow-lazy-heap.md)，独立内核页表、分段权限和过渡页见[内核地址空间设计](kernel-address-space.md)；下面的 eager/Bare/RWX 描述不代表新版正常 Shell。对照历史源码前按[索引](../index.md)切到正确标签。

## 存储归属

内核静态区保留页对齐的 8 MiB `HEAP_SPACE`，接入 `buddy_system_allocator 0.9.1`。堆对象和 `Frame` 共用这块池。`Frame` 留出 64 KiB 堆预算，按 `Layout(4096,4096)` 清零分配，持有地址，Drop 时归还；统计只涵盖 Frame 包装的页。所有权结构见 [mm.rs](../../os/src/mm.rs)。

| 资源 | 拥有者 | 释放时机 |
| --- | --- | --- |
| 启动栈 | 内核静态区 | 整次运行保留 |
| 页表页 | `Memory.tables` | 地址空间丢弃 |
| 用户代码、数据、栈页 | `Memory.pages` | 地址空间丢弃 |
| 地址空间 | `Task.memory` | exit 或成功 exec 替换 |
| Zombie 退出记录 | 固定任务表项 | wait 成功回收 |

每个进程分别分配根页表与用户物理页。fork 逐页 eager copy，未实现写时复制。Vec、文件对象和块缓存消耗普通堆；Frame 数恢复不等于对整个堆做了泄漏审计。

## 映射与权限

| 虚拟范围 | 物理关系 | 权限与用途 |
| --- | --- | --- |
| `0x10000..0x7fc000` 中 ELF LOAD 页 | 每进程独立分配 | 按段 RX / R / RW，U=1；其余洞不映射 |
| `0x7fc000..0x800000` | 每进程独立分配，4 页 | 用户栈 RW，U=1 |
| 从 `0x80000000` 起的对齐 1 GiB | 恒等映射，根第 2 项叶 | RWX、U=0；包含当前机器 RAM、内核与堆 |
| `0x10000000..0x10009000` | 恒等映射，4 KiB 页 | RW、U=0；串口与 VirtIO MMIO |

页表标志 V=1，并预设 A/D，减少当前 QEMU 组合下的访问/脏位处理需求。内核 RAM 映射没有按代码、只读数据、堆拆权限，也没有 ASID 优化。U=0 拒绝用户访问内核页；用户写入代码页也会被页权限拒绝。

```mermaid
flowchart LR
    accTitle: 两个进程的地址翻译
    accDescr: A 和 B 的同一虚拟地址经各自根页表指向不同物理页，内核映射均禁止用户访问。
    a["A 的 VA 0x7fc000"] --> root_a["A 根页表"] --> page_a["A 的物理页：111"]
    b["B 的 VA 0x7fc000"] --> root_b["B 根页表"] --> page_b["B 的物理页：222"]
    root_a --> kernel["恒等内核映射 U=0"]
    root_b --> kernel
```

## ELF 与执行准备

纯逻辑 [ELF 解析器](../../learning-core/src/elf.rs)先验证 ELF64、小端、RISC-V、可执行文件、头表边界、地址溢出、段大小/对齐、R/RX/RW、页范围重叠与位于可执行段内的入口。仅处理 PT_LOAD。裸机加载器再为段与四页栈申请零页，复制文件字节，因此段内未从文件初始化的区域保持零。

exec 使用一个 UTF-8 命令字符串，按 ASCII 空白分词，并支持单引号、双引号和单引号外的反斜杠转义；引号内的空白属于参数，空引号保留空参数。调用端字符串上限 255 字节，地址空间装载上限 16 个参数、每参数 255 字节；总字符串上限先于单参数上限约束普通 exec。参数零结尾字符串和 argv 指针表放在用户栈，a0=argc、a1=argv，sp 按 16 字节对齐。这是项目自己的入口 ABI。

## Trap 与用户缓冲区

单核、内核中断关闭，内核调用完成后才返回/轮转；没有保存等待中的内核调用栈帧。所有进程共用启动栈，用户现场保存在各自 `Context`。trap 入口先依赖当前页表中共同内核恒等映射，Rust handler 切 `satp` 为 Bare；返回前 activate 目标页表并 `sfence.vma`。内核在 Bare 下用显式物理页翻译，未使用 SUM 直接解引用用户虚拟指针。

`valid(start,len,write)` 先 checked_add 排除溢出，再检查用户上界及范围内每一页的存在、U、R 或 W。copy_in 读取用户页；copy_out 写用户页。传入错误返回 EFAULT，不把坏 syscall 参数升级为内核 panic。空区间仍接受上界检查，但不访问页面。缓冲区仍会使用 Vec 分配，接口长度与文件大小受当前堆容量约束。

## 验证与边界

`make test CASE=T08` 观察同 VA 独立数据；T09 检查跨页 EFAULT、内核页 load fault 与 peer 继续；T10 六轮 fork/exec/wait 检查父子数据分离、退出码和页数基线恢复。T08 的 self_test / L09 另外观察受控页预算耗尽、地址唯一、释放重用与恢复零页。日志的具体页数、PC 和物理地址随构建变化，判定依赖数据、异常类型和统计关系。

目前没有交换、按需分页、COW、多核、浮点上下文或完整内核内存权限强化。机制定义参考 [RISC-V 特权规范](https://docs.riscv.org/reference/isa/priv/supervisor.html)，学习延伸见 [rCore 第四章](https://rcore-os.cn/rCore-Tutorial-Book-v3/chapter4/index.html)。
