# L03：宿主测试通过，为什么裸机编译失败

问题：`no_std` 库为什么还能执行宿主测试？前置为第 03—05 章，基线为 `lesson-07`。starter 去掉库的 `#![no_std]`，观察宿主与裸机目标的差异；solution 恢复属性。

## 准备与运行

先按环境说明安装项目固定工具链和裸机目标，再在 Linux 仓库根目录执行。

```sh
REPO_DIR="$(pwd)"
LAB_DIR="$REPO_DIR/labs/L03"
git tag --list lesson-07
git worktree add --detach ../mini-os-L03 lesson-07
cd ../mini-os-L03
cargo test -p learning-core
cargo check -p learning-core --target riscv64gc-unknown-none-elf
git apply --check "$LAB_DIR/starter.patch"
git apply "$LAB_DIR/starter.patch"
cargo test -p learning-core
cargo check -p learning-core --target riscv64gc-unknown-none-elf
```

基线两项通过；starter 的宿主测试仍通过，裸机 check 预期报无法找到目标 `std`（通常为 E0463）。若基线也失败，应先解决工具链/目标安装，不能把缺目标与本实验故意引入的 std 依赖混为一谈。

## 源码、修复与问题

阅读 `learning-core/src/lib.rs` 顶部属性和 `use core::ops::Range`。库只使用 core 与固定数组，没有操作系统文件、线程或堆分配需求。测试 harness 在 Linux 运行，链接宿主 std；被测试库仍按自身 no_std 约定编译。

```sh
git apply --check "$LAB_DIR/solution.patch"
git apply "$LAB_DIR/solution.patch"
cargo test -p learning-core
cargo check -p learning-core --target riscv64gc-unknown-none-elf
```

讲给老师：“测试程序运行在宿主，库本身的依赖边界仍是 core。去掉 no_std 后 Rust 默认引入 std，在 Linux 有这套库，而裸机目标没有，所以只做宿主测试不足以确认目标构建。”参考见 [solution.md](solution.md)。

## 恢复

solution 恢复原属性。若停在 starter 状态，核对无手动修改后反向应用 starter。

```sh
git diff --exit-code
cd "$REPO_DIR"
git worktree remove ../mini-os-L03
```
