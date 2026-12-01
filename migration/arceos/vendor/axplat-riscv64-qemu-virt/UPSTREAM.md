# axplat-riscv64-qemu-virt 0.1.0

本目录来自 crates.io 固定版本 0.1.0，原包 SHA256 为 `40f16634061d2efb7a0ee5fd9ec339d75547b3a967d238b9ba5711c5c6f01c5a`，包内版本信息指向 [axplat_crates 源码](https://github.com/arceos-org/axplat_crates/tree/d2a5e61a6b735243a5f0435ccd13bb826849e7a0/platforms/axplat-riscv64-qemu-virt)。作者及许可选项保存在 Cargo.toml，按其中的 Apache-2.0 选项使用，见 [LICENSE.Apache2](LICENSE.Apache2)。

`src/mem.rs` 修正可用内存范围。保留低端 OpenSBI 区域后，RAM 范围的终点仍为平台配置的物理内存基址加长度。固定的 128 MiB QEMU 配置返回从 `0x80200000` 到 `0x88000000` 的半开区间。

`src/irq.rs` 将设备 IRQ 路由至 hart 0 的 supervisor context 1。驱动注册时设置源优先级与 enable 位，外部中断时读取 claim，调用驱动，最后 complete。首次使用者是 UART0 的接收中断 10。CPU 定时器仍使用原有 handler。当前适配范围是单核 QEMU virt。
