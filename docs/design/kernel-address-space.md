# 独立内核 Sv39 地址空间

本轮选择和实现：在既有单核、SIE=0、共享内核调用栈及 syscall 边界状态机上升级，不改调度模型。备选高地址内核要求重写物理访问/DMA，逐任务内核栈则引入本轮不需要的挂起模型，因此选择受限身份映射。

内核建立于 allocator 初始化之后、文件系统和用户空间创建之前。链接器页对齐导出 text RX、rodata R、data/bss RW、8MiB allocator RW、64KiB 主栈 RW、预留应急栈 RW；栈下 guard 不映射。MMIO 仅覆盖实际探测的八个 VirtIO 页，均 RW/NX；串口沿用SBI调用，不需内核UART映射。页表 Frame 从已身份映射的堆分配，VirtIO IdentityHal 保持 VA=PA。普通用户 VA 不映射到内核页表。

异常过渡代码和数据各一页，位于链接器导出的独立身份地址。两种页表都以 U=0 映射：代码 RX，数据 RW/NX。数据保存一个全局 Context、内核 token、待返回用户 token、内核栈和 Rust handler 地址。仅单 hart、无嵌套用户异常，因此不需逐任务 trapframe。Task.ctx 仍归任务，返回指针在内核页表下拷贝到全局过渡现场；用户页表只借用过渡物理页，不拥有它们。

|阶段|satp|可访问区域|现场|下一步|
|---|---|---|---|---|
|启动初始化|Bare|物理设备/RAM|启动栈|启用内核页表|
|用户执行|用户 Sv39|用户页、U=0过渡页|用户寄存器|trap 到过渡代码|
|入口保存|用户 Sv39|过渡代码/数据|过渡 Context，sscratch交换用户sp|切内核token、sfence|
|Rust/调度/idle|内核 Sv39|内核段/堆/栈/MMIO|Task.ctx及主栈|选任务但不切用户token|
|返回准备|内核 Sv39|Task.ctx和过渡页|复制至过渡Context|最后汇编切用户token|
|返回恢复|用户 Sv39|过渡代码/数据|恢复所有整数寄存器、sepc、sstatus|sret|

SSCRATCH在用户执行期间指向过渡Context；内核stvec指向独立fatal入口，先换应急栈后诊断，不尝试任意内核故障恢复。SPP=0/SPIE=1，SUM/SIE关闭；timer只有用户可抢占。地址一致避免高地址别名la重定位问题，仍核对ELF段与反汇编。

顺序：A冻结基线、先真实旧机制保护RED，再链接/内核页表/审计/最小设备启动；B过渡/Context/调度/idle/寄存器；C删除分页运行Bare和宽RWX、guard与四个独立内核故障及用户攻击探针；D全部旧新场景、默认长测试、对比、升级和正常shell/临时磁盘重启。

计数保持MEMINFO与VMSTAT V1意义：Frame仍仅实际分配物理页，data仍共享用户数据物理页，table包括常驻内核表。过渡页/栈来自ELF静态保留，不能冒充动态table/data。最终用户释放后Frame回内核表常驻基线；T23实际堆回该次内核初始化后基线。实际PTE遍历审计段权限、别名、U/A/D和guard，不只检查配置。

验收：T24—T27四个独立预期S态page fault（text写、rodata写、heap执行、坏栈guard）；T28用户对内核及过渡页R/W/X隔离；T29整数现场及正常访问。各故障必须有探针前记录、准确PC/stval/SPP/Sv39/token、无成功后标记，QEMU正常确定性退出。既有T08—T23/P01及shell使用新版页表；T01—T07历史无分页课保留Bare且用独立legacy入口。常驻引用不随exec/exit释放，最后用户空间释放时仍运行于内核页表。

```mermaid
flowchart LR
    accTitle: 用户与内核页表切换
    accDescr: 用户异常先保存到两种页表共同可见的过渡页，切内核后调度，最终在过渡汇编中切回被选中用户页表。
    U["用户 Sv39"] --> S["过渡页保存 Context"] --> K["内核 Sv39：Rust/调度/idle"]
    K --> C["Task.ctx 复制到过渡页"] --> R["汇编切用户 satp，恢复寄存器"] --> U
```

机制依据：[RISC-V Supervisor ISA 1.13](https://docs.riscv.org/reference/isa/v20260120/priv/supervisor.html)的 SPP/SIE/SPIE、SUM、satp、Sv39 PTE 与 SFENCE.VMA 规则；不依赖该页面列举的新双异常扩展。目标是既有 QEMU/固件组合，实际地址、异常和资源结果另见本轮 iterations 记录。
