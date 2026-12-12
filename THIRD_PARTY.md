# 第三方来源与许可

本项目新增内核接入代码、纯逻辑、用户命令、中文教程和实验围绕教学目标编写。easy-fs 直接复用固定上游；堆分配和 VirtIO 使用已有 crate，不把依赖改名宣称全部自研。下面分别记录直接复用、机制参考和外部工具。

## 直接分发与编译依赖

| 组件 | 固定来源 | 使用范围与许可 |
| --- | --- | --- |
| ArceOS | [官方 v0.2.0](https://github.com/arceos-org/arceos/tree/7e52baa8bed7a9dbfc59acfb9e07d3f71551d651)，提交 `7e52baa8bed7a9dbfc59acfb9e07d3f71551d651` | `third_party/arceos` 固定子模块；迁移入口使用其启动、HAL、分配、分页和内核线程。保留上游全部许可证；workspace 声明 GPL-3.0-or-later OR Apache-2.0 OR MulanPSL-2.0，具体文件沿用原许可。不是 MiniOS 自研内核代码；原 easy-fs GPL 许可不变。 |
| axcpu 本地副本 | crate 0.2.2，上游提交 `92fd5345aa68938f8796302984e9b69838c85c8a` | `migration/arceos/vendor/axcpu`，保留作者和版本；本地增加 RISC-V 用户异常与可变 syscall 返回现场回调。按声明中的 Apache-2.0 选项使用，附许可文本与 [来源记录](migration/arceos/vendor/axcpu/UPSTREAM.md)。 |
| axplat-riscv64-qemu-virt | crate 0.1.0，提交 `d2a5e61a6b735243a5f0435ccd13bb826849e7a0` | 修正扣除固件保留区后的 RAM 长度，并接通单核 QEMU virt 的 PLIC 外部中断。采用 Apache-2.0 许可，保留上游作者、版本与许可选项。[来源与补丁范围](migration/arceos/vendor/axplat-riscv64-qemu-virt/UPSTREAM.md) |
| axdriver_virtio | [axdriver_crates v0.1.2](https://github.com/arceos-org/axdriver_crates/tree/84eb2170f865e6fa29b78995a86f4fcdcede63df/axdriver_virtio) | ArceOS 迁移入口使用本地副本，传递只读设备状态与 FLUSH 结果。使用 Apache-2.0 许可选项，见[来源和改动](migration/arceos/vendor/axdriver_virtio/UPSTREAM.md)。 |
| OpenSBI（ArceOS迁移入口） | [官方 v1.3 Release](https://github.com/riscv-software-src/opensbi/releases/tag/v1.3)，`opensbi-1.3-rv-bin.tar.xz` 的 lp64 generic fw_jump.bin | `migration/arceos/firmware.py` 固定下载地址及双重SHA256，仅下载到忽略的build目录；BSD-2-Clause，许可见[固定版本COPYING.BSD](https://github.com/riscv-software-src/opensbi/blob/v1.3/COPYING.BSD)。不替换下列旧版固件。 |
| easy-fs | [rCore-Tutorial-v3 第六章](https://github.com/rcore-os/rCore-Tutorial-v3/tree/47bbec297476f0009b8b3ac99fc9fb11743bd837/easy-fs)，提交 `47bbec297476f0009b8b3ac99fc9fb11743bd837` | 整个 `easy-fs/` 文件系统源码；GPL-3.0，保留 [LICENSE](easy-fs/LICENSE) 与[接入记录](easy-fs/UPSTREAM.md) |
| OpenSBI | [上游](https://github.com/riscv-software-src/opensbi)，Ubuntu `opensbi` 包 `0.9-2~ubuntu0.20.04.2` 的 `generic/fw_jump.bin` | `bootloader/opensbi-riscv64.bin`，运行日志 v0.9；BSD-2-Clause，保留包内完整授权 [OPENSBI-COPYRIGHT](bootloader/OPENSBI-COPYRIGHT) |
| buddy_system_allocator | [crate 0.9.1](https://docs.rs/crate/buddy_system_allocator/0.9.1) | 内核有限堆；MIT；通过 Cargo 下载，不在仓库复制源码 |
| virtio-drivers | [crate 0.1.0](https://docs.rs/crate/virtio-drivers/0.1.0) | legacy MMIO 块设备、轮询队列与 DMA 接口；MIT；本项目实现 Hal/BlockDevice 适配 |
| spin | [crate 0.9.9](https://docs.rs/crate/spin/0.9.9) | 文件对象、驱动和缓存 Mutex；MIT |
| lazy_static | [crate 1.5.0](https://docs.rs/crate/lazy_static/1.5.0) | easy-fs 静态缓存管理；MIT OR Apache-2.0 |

依赖版本和校验由 [Cargo.lock](Cargo.lock) 固定，间接依赖包括 bitflags、log、lock_api、scopeguard；其许可随对应 crate 源码提供。M3 直接依赖许可按该版本 Cargo 元数据核对。构建使用 lock，不默认更新上游。

ArceOS 迁移使用独立 Cargo.lock。2026-11-10 的本地底座修改由 [arceos.patch](migration/arceos/patches/arceos.patch) 和配套哈希清单记录：页分配回滚、fallible 任务准备、取消任务闭包回收、实际阻塞状态观察及异常链接段。失败注入仅由测试特性开启；构建对固定源码应用补丁并拒绝覆盖其他编辑，不把这些修改称作上游已经合入。

同日 exec 迁移补充当前任务保存/硬件页表根的同步切换接口与 `SYSCALL_FRAME` 链接段。实现职责划分参考 StarryOS 公开维护提交 `2e075accf4fb0aefdd1d252ebd9ccf29727d9923` 的用户线程、execve 和 ELF 装载器；只阅读设计，没有复制源码或新增该项目依赖。获奖年份、来源与参赛版本的区别见[迁移计划](docs/plans/2026-11-10-arceos-exec.md)。

固件 SHA256：`8f67ffcb51092ed53f36ea9ac5add1dd760774ba112596edf43f27627814ee86`。它标识实际固件，不是本项目内核的功能证据。

## easy-fs 的本地修改

上游文件保留作者归属和 GPL-3.0。Cargo 依赖固定为 spin 0.9.9、lazy_static 1.5.0，补 license 元数据并移除在 workspace 中无效的 release profile；导出 `block_cache_sync_all` 供打包器和内核正常关闭刷新；新增 `Inode::size` 供写前/挂载容量检查。`CacheData` 的裸分配新增空指针检查，空分配调用 `handle_alloc_error`，避免继续构造空 Box；具体差异以 [UPSTREAM.md](easy-fs/UPSTREAM.md) 与 Git 为准。

原内核的 [fs_device.rs](os/src/fs_device.rs) 扫描设备并适配 legacy VirtIO。ArceOS 版使用自己的[设备层](migration/arceos/src/disk.rs)。共享的 [mini-vfs](vfs/src/lib.rs) 处理固定布局挂载、路径、打开文件和配额。[fs-pack](tools/fs-pack/src/) 负责离线打包、检查与更新。

本项目在上游 easy-fs 上增加可失败的块分配、准备失败回滚、目录与空槽复用、删除后延迟回收、跨设备缓存隔离和可失败的块 I/O。原 32 MiB 格式继续使用。另提供带 2 MiB 前缀的[重做日志和孤儿表](docs/design/storage-journal.md)，仅在 ArceOS 的 34 MiB 日志盘上启用。许可与上游出处见 [UPSTREAM](easy-fs/UPSTREAM.md)。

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
