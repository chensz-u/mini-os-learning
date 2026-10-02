# 16：不同程序的内存怎样隔开

本章回答：同地址隔离、页权限和 syscall 参数检查分别解决什么问题？前置为第 09、14—15 章，使用 M3 `lesson-16` / `v0.3.0`。命令在 Linux/WSL2 仓库根目录执行。

## 先看两个程序使用同一地址

```sh
make test CASE=T08
cat tests/logs/T08.log
make test CASE=T09
cat tests/logs/T09.log
```

T08 应出现 `USER isolate_a value=111`、`USER isolate_b value=222` 和 `RESULT T08 complete`。两个程序在自己的 `0x7fc000` 写值，主动 yield 五次后再读回来并断言。单看两个常量的打印不够；源码中的写、让出、重读与断言组成了互不覆盖的证据。用户栈顶在 `0x800000`，此地址取四页栈的底部，实验仍须保持当前有限栈使用前提。

对照 [isolate_a.rs](../../user/src/bin/isolate_a.rs)、[isolate_b.rs](../../user/src/bin/isolate_b.rs) 和 [mm.rs](../../os/src/mm.rs) 的 `add_page`。同 VA 经不同根页表指向不同 Frame；没有靠给两个程序改地址来避开冲突。T08 是有限的两个任务与该地址的检查，不等于测试了每个虚拟地址。

## 两类错误必须分开解释

T09 中 `protect` 先用跨两页栈的合法范围输出 OK、返回 2，再将实验页末尾跨进未映射页的范围交给 write，得到 `USER cross-page valid=2 invalid=-14`；随后直接读取 `0x80200000`，出现 `[fault] protect cause=13`，最后 `USER peer complete`、`RESULT T09 complete`。前一个是内核检查参数后返回 EFAULT，后一个是 CPU 对 U 态内存 load 的权限检查产生页异常。用户 fault 结束该进程，内核继续 peer；如果出现 `KERNEL PANIC`，便是另一种失败。

页权限约束用户自己的读写执行；syscall 参数检查约束内核代表用户做的访问。内核有更高权限，若把用户地址直接当裸物理指针，U=0 页保护不能替内核判断用户是否有权请求该数据。当前 trap handler 先切 Bare，所以 [syscall.rs](../../os/src/syscall.rs) 通过当前进程 `Memory::copy_in/copy_out` 明确翻译用户页。

## 为什么必须检查整段范围

write 接受 `start,len`，不能只检查 start。先 checked_add 防止地址加长度溢出，再逐页确认存在、U 与读权限；read 和 wait 写回用户空间还要求写权限。页内偏移加到对应 Frame 的地址上，每遇到页边界就换下一页。

[L11](../../labs/L11/README.md) 要求画出起点、页边界和末尾，并对照 `valid` 的循环。成功输入是 `0x7fcfff,2`；失败输入是 `0x400ffe,4`，首地址在实验 RW 页，末页 `0x401000` 是洞。两个返回值分别断言 2 与 -14，不能把拒绝一切跨页也当作通过。T09 关闭定时轮转以固定保护 fault 后 peer 继续的观察顺序。

继续 [L10](../../labs/L10/README.md) 记录同 VA 与不同值，填一张证据表：用户写入的地址、读回值、页权限、异常 cause、出错后哪个任务继续。PC、物理页地址随构建变化，不要求照抄另一份日志。

解释题：把所有用户页都设 U=1、RWX，仍会得到 T08 的两个值吗？有可能，因为独立存储仍在；但代码写保护和不可执行数据保护丢失。因此数据隔离与权限最小化是不同检查。

讲给老师：“同虚拟地址使用各自页表，所以数据不互相覆盖。直接读内核页由 CPU 拒绝；write 的坏参数由内核检查后返回错误。保护、参数验证和故障后续行三件事共同构成这次观察。”

[上一章](15-address-translation.md) · [下一章](17-process-lifecycle.md) · [内存设计](../design/memory.md) · [返回索引](../index.md)
