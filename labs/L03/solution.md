# L03 参考解释

`#![no_std]` 把库的默认标准库依赖替换为 core。core 包括整数、切片、Option、Result 等基本设施；它不提供 Linux 文件、线程等服务。learning-core 的固定队列和解析器无需宿主服务，所以同一源码同时被宿主测试与裸机内核复用。

默认 `cargo test` 的测试 harness 在宿主运行，因此它存在 std，不代表库需要 std。`--target riscv64gc-unknown-none-elf` 让编译器检查裸机目标，在该目标上隐式 std 依赖被识别。修复是恢复 no_std，而不是给裸机程序安装 Linux 标准库。

solution.patch 恢复属性；执行宿主测试与裸机 check，分别保留结果。check 不启动内核，QEMU 的启动行为仍需独立检查。

## 交付验证范围

交付检查使用 lesson-07 的冻结基线（2536428）：两份补丁通过 git apply --check 和实际应用；starter 的宿主测试通过，裸机 check 出现 std E0463；solution 后宿主测试及裸机 check 通过，源码按字节恢复基线。
