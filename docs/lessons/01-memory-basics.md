# 01：地址、栈和堆

本章回答：保存一个数，与保存指向这个数的地址，差别在哪里？先读第 00 章，使用 M1。示例在 Linux 宿主运行，内核源码只作对照。

## 熟悉的 C 返回值

在 Linux 终端执行下列命令，写入临时示例，避免改动内核：

```sh
cat > /tmp/l01-value.c <<'EOF'
#include <stdio.h>
int value(void) { int number = 42; return number; }
int main(void) { int saved = value(); printf("%d\n", saved); return 0; }
EOF
cc -std=c11 -Wall -Wextra /tmp/l01-value.c -o /tmp/l01-value
/tmp/l01-value
```

预期输出 `42`。`value` 返回数值，调用者保存结果；函数中的局部对象结束生存期，不妨碍返回值继续使用。若改为 `return &number`，返回的地址指向已结束生存期的局部对象，调用者解引用属于无效访问。不要用“某次没有崩溃”证明地址仍有效。

Rust 的引用检查会拒绝同类错误：

```rust
// 解释用的错误示例，不加入工程。
fn bad() -> &'static i32 {
    let number = 42;
    &number
}
```

这里的 `'static` 声明不能把局部变量变为永久对象。编译器会拒绝返回局部变量的引用。[Rust 官方生存期说明](https://doc.rust-lang.org/book/ch10-03-lifetime-syntax.html)

## 栈和堆如何理解

栈常用来保存调用过程中需要的局部数据与寄存器；具体变量也可能被优化进寄存器，不能只从源码断言每个变量的物理位置。堆用于按需分配对象，分配器负责管理空间；Rust 的 `Box` 拥有堆对象，`Box` 值本身又有自己的存放位置。

基础库的固定队列使用结构体内嵌的 `[i32; N]`，不调用堆分配器。这不意味着它永远位于栈：结构体放在哪里，其内嵌数组就跟随放在那里。当前 M1 内核还没有堆分配器，启动汇编直接预留一段空间供函数调用使用。

## 源码与运行

在仓库根目录执行：

```sh
make host-test
make build CASE=T01
riscv64-linux-gnu-nm -n build/kernel.elf
```

读[基础库](../../learning-core/src/lib.rs)的 `FixedQueue`，找出数组、`head` 和 `len`；再读[入口汇编](../../os/src/entry.S)的 `.space 65536` 与 `la sp, boot_stack_top`。在符号表定位栈底、栈顶，二者差值应为 65536。原始 M1 为 `0x80205000..0x80215000`，修改代码后按产物重新读地址。

## 小实验与答案

在[测试文件](../../learning-core/tests/core_behaviors.rs)找 `single_slot_queue_can_be_reused`，先预测容量为 1 时第二次加入会怎样，再运行：

```sh
cargo test -p learning-core single_slot_queue_can_be_reused
```

预期测试通过：第一个元素留下，额外加入返回 `Full`；取出后空间再使用。解释题：“返回局部变量的值为什么有效，返回局部变量地址为什么不有效？”参考口述：“值交给调用者保存，地址只描述原对象的位置；原对象的生存期结束后，那个地址不再提供有效对象。”

若测试失败，先检查是否修改了队列容量与断言。栈容量检查失败则回看 `.space` 和链接段，不根据日志一句 `stack ready` 直接下结论。

[下一章：刚好够用的 Rust](02-rust-basics.md) · [返回索引](../index.md)
