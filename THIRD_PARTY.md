# 第三方来源与许可

本项目新增内核接入代码、纯逻辑、用户命令、中文教程和实验围绕教学目标编写。easy-fs 直接复用固定上游；堆分配和 VirtIO 使用已有 crate，不把依赖改名宣称全部自研。下面分别记录直接复用、机制参考和外部工具。

## 直接分发与编译依赖

| 组件 | 固定来源 | 使用范围与许可 |
| --- | --- | --- |
| easy-fs | [rCore-Tutorial-v3 第六章](https://github.com/rcore-os/rCore-Tutorial-v3/tree/47bbec297476f0009b8b3ac99fc9fb11743bd837/easy-fs)，提交 `47bbec297476f0009b8b3ac99fc9fb11743bd837` | 整个 `easy-fs/` 文件系统源码；GPL-3.0，保留 [LICENSE](easy-fs/LICENSE) 与[接入记录](easy-fs/UPSTREAM.md) |
| OpenSBI | [上游](https://github.com/riscv-software-src/opensbi)，Ubuntu `opensbi` 包 `0.9-2~ubuntu0.20.04.2` 的 `generic/fw_jump.bin` | `bootloader/opensbi-riscv64.bin`，运行日志 v0.9；BSD-2-Clause，保留包内完整授权 [OPENSBI-COPYRIGHT](bootloader/OPENSBI-COPYRIGHT) |
| buddy_system_allocator | [crate 0.9.1](https://docs.rs/crate/buddy_system_allocator/0.9.1) | 内核有限堆；MIT；通过 Cargo 下载，不在仓库复制源码 |
| virtio-drivers | [crate 0.1.0](https://docs.rs/crate/virtio-drivers/0.1.0) | legacy MMIO 块设备、轮询队列与 DMA 接口；MIT；本项目实现 Hal/BlockDevice 适配 |
| spin | [crate 0.9.9](https://docs.rs/crate/spin/0.9.9) | 文件对象、驱动和缓存 Mutex；MIT |
| lazy_static | [crate 1.5.0](https://docs.rs/crate/lazy_static/1.5.0) | easy-fs 静态缓存管理；MIT OR Apache-2.0 |

依赖版本和校验由 [Cargo.lock](Cargo.lock) 固定，间接依赖包括 bitflags、log、lock_api、scopeguard；其许可随对应 crate 源码提供。M3 直接依赖许可按该版本 Cargo 元数据核对。构建使用 lock，不默认更新上游。

固件 SHA256：`8f67ffcb51092ed53f36ea9ac5add1dd760774ba112596edf43f27627814ee86`。它标识实际固件，不是本项目内核的功能证据。

## easy-fs 的本地修改

上游文件保留作者归属和 GPL-3.0。Cargo 依赖固定为 spin 0.9.9、lazy_static 1.5.0，补 license 元数据并移除在 workspace 中无效的 release profile；导出 `block_cache_sync_all` 供打包器和内核正常关闭刷新；新增 `Inode::size` 供写前/挂载容量检查。`CacheData` 的裸分配新增空指针检查，空分配调用 `handle_alloc_error`，避免继续构造空 Box；具体差异以 [UPSTREAM.md](easy-fs/UPSTREAM.md) 与 Git 为准。

本项目新增 `os/src/fs.rs` 负责设备扫描、legacy VirtIO 适配、固定布局挂载校验、文件名/模式/容量边界；`tools/fs-pack/` 负责把真实 ELF 写进专用映像。这些是接入层，不改称自研整套文件系统。2026-10-05本地扩展增加checked inode/数据/索引分配、失败回滚、目录空槽复用、detach/reclaim和真实位图统计，并修复仅以块号索引导致的跨设备缓存污染。磁盘布局和原GPL许可不变。内核/打包器新增路径采用checked接口，原初始化兼容方法仍保留。单文件1 MiB、逻辑配额24 MiB、64个可见根项继续适用，删除但仍打开的文件仍占配额；不宣称全局OOM、设备错误或断电恢复。

后续更新先比对固定提交、许可与接入差异，重新跑宿主文件测试及 T11/T12，再登记新版本。不得仅追新版本替换驱动而跳过实际 legacy QEMU 兼容检查。

## 参考资料与外部工具

| 来源 | 固定信息与用途 |
| --- | --- |
| [rCore-Tutorial-v3 第一章](https://github.com/rcore-os/rCore-Tutorial-v3/tree/85fe952a04c4b671fef1beb2f470591ae7ea5123) | 提交 `85fe952a04c4b671fef1beb2f470591ae7ea5123`，GPL-3.0；未修改环境对照基线，实际记录独立保存 |
| [rCore-Tutorial-Book-v3](https://rcore-os.cn/rCore-Tutorial-Book-v3/) | 机制与学习顺序参考；新增中文教程独立表述，图为按本项目数据流编写的 Mermaid，未复制教材正文与图 |
| [RISC-V 特权规范](https://docs.riscv.org/reference/isa/priv/supervisor.html) | Sv39、权限、CSR 与 fence 机制核对；当前实现以代码和实测为准 |
| [QEMU virt](https://www.qemu.org/docs/master/system/riscv/virt.html) | 外部模拟工具，本地验证 4.2.1；不分发 QEMU 程序，许可由其发行包提供 |

参考基线与本项目日志分开保留在 `docs/demos/`。上游启动成功不是本项目机制实现证据，读参考资料也不等于复制全部内核。

## 本项目许可

本项目源码和新增教学文字采用 [GNU GPL v3](LICENSE)。easy-fs 保留上游许可，OpenSBI 及 Cargo 依赖保留自身许可；分发时同时保留相应授权和来源记录。本页描述实际采用范围，不作生产级、完全独立研发或任意平台兼容声明。
