# axdriver_virtio 0.1.2

本目录取自 [axdriver_crates v0.1.2 的固定提交](https://github.com/arceos-org/axdriver_crates/tree/84eb2170f865e6fa29b78995a86f4fcdcede63df/axdriver_virtio)。作者、仓库和许可选项沿用上游 workspace 的声明。本项目按 Apache-2.0 选项使用，附[许可文本](LICENSE.Apache2)。

MiniOS 的迁移 workspace 通过 Cargo 的本地 patch 选用这里的封装。独立的 Cargo.toml 展开上游 workspace 字段，将同仓库的依赖指向原 v0.1.2 标签。提交由迁移入口的 Cargo.lock 固定，底层 virtio-drivers 保持 0.7.4。

只有 `src/blk.rs` 修改了驱动行为。新增 `read_only()` 读取已协商的只读特性，将原先直接返回成功的 `flush()` 改为调用底层设备并映射错误。底层只在协商了 FLUSH 时发送请求。上游原始 `src/blk.rs` 的 SHA256 为 `b9c06f9b40e12f1160141f3ade1b8be7dfb8be37e786f6b204494b53f40fc21d`。其余三个 Rust 文件与固定提交一致，当前磁盘内核只启用块设备。
