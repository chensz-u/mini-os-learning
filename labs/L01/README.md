# L01：值与地址

问题：复制变量的值，和保存它的地址，有什么区别？前置为第 01 章、C 的变量和指针。基线为 `lesson-07`（M1）；编译器是 Linux 的 `cc`，这项实验不运行 QEMU。

## 准备与运行

在包含本实验文件的仓库根目录执行，确认标签存在且工作树中的个人修改已经保存。独立 worktree 不复制主工作树中的未提交修改。

```sh
REPO_DIR="$(pwd)"
LAB_DIR="$REPO_DIR/labs/L01"
git tag --list lesson-07
git worktree add --detach ../mini-os-L01 lesson-07
cd ../mini-os-L01
cc -std=c11 -Wall -Wextra -Werror -O0 "$LAB_DIR/value_address.c" -o /tmp/mini-os-L01
/tmp/mini-os-L01
```

应观察 `before value=42 copy=42` 与 `after value=7 copy=42`，两次 p 与 &value 相同。地址数值每次运行可能不同，不把示例地址写进断言。程序只解引用当前仍存活的 `value` 的合法指针，没有访问猜测的地址。

## 阅读与解释题

阅读 [value_address.c](value_address.c)，标出值、指针和地址的整数表示。将 `int copy = value` 改成 100 后重新编译，解释为什么通过 p 改 value 不会改 copy。变量通常由宿主实现放在栈或寄存器等位置，C 源码的自动存储期并不承诺它必然占用机器栈。

讲给老师：“copy 保存取值时的 42；p 保存 value 的地址，*p 操作的还是同一个 value。地址打印出来是定位信息，把地址数值变成整数不会创建一个新的可读对象。”参考解释见 [solution.md](solution.md)。

## 恢复

若修改了实验文件，手动恢复自己改过的 copy 初值；不要覆盖其他个人修改。基线 worktree 没有源码变化，输出位于 `/tmp`。

```sh
cd "$REPO_DIR"
git worktree remove ../mini-os-L01
```
