# axplat-riscv64-qemu-virt 0.1.0

本目录来自 crates.io 固定版本 0.1.0，原包 SHA256 为 `40f16634061d2efb7a0ee5fd9ec339d75547b3a967d238b9ba5711c5c6f01c5a`，包内版本信息指向 [axplat_crates 源码](https://github.com/arceos-org/axplat_crates/tree/d2a5e61a6b735243a5f0435ccd13bb826849e7a0/platforms/axplat-riscv64-qemu-virt)。作者及许可选项保存在 Cargo.toml，按其中的 Apache-2.0 选项使用，见 [LICENSE.Apache2](LICENSE.Apache2)。

功能改动只在 `src/mem.rs`。保留低端 OpenSBI 区域后，RAM 范围的终点仍为平台配置的物理内存基址加长度。固定的 128 MiB QEMU 配置返回从 `0x80200000` 到 `0x88000000` 的半开区间。
