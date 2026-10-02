# 第三方来源与许可

M1 的内核与基础逻辑按本项目教学目标编写，教程围绕当前源码组织。参考平台约定或阅读上游不等于整份内核从上游复制；若后续加入上游组件，将按目录、提交和改动范围逐项登记。

## 当前参考与复用

| 项目 | 来源与固定信息 | 用途与许可处理 |
| --- | --- | --- |
| rCore-Tutorial-v3 第一章 | [官方仓库](https://github.com/rcore-os/rCore-Tutorial-v3)，提交 [`85fe952a04c4b671fef1beb2f470591ae7ea5123`](https://github.com/rcore-os/rCore-Tutorial-v3/tree/85fe952a04c4b671fef1beb2f470591ae7ea5123) | 未修改的环境对照基线、启动机制参考；上游 GPL-3.0 |
| rCore-Tutorial-Book-v3 | [官方教程](https://rcore-os.cn/rCore-Tutorial-Book-v3/chapter1/index.html) | 机制与学习路线参考；本项目新增教程为原创表述，未复制教材正文或图 |
| OpenSBI | [官方仓库](https://github.com/riscv-software-src/opensbi)，实际固件来自 Ubuntu `opensbi` 包 `0.9-2~ubuntu0.20.04.2` 的 `generic/fw_jump.bin` | 分发固件 `bootloader/opensbi-riscv64.bin`，日志版本 v0.9；上游采用 BSD-2-Clause，保留包内完整授权 [OPENSBI-COPYRIGHT](bootloader/OPENSBI-COPYRIGHT) |
| QEMU | [官方 `virt` 文档](https://www.qemu.org/docs/master/system/riscv/virt.html)，M1 实测 QEMU 4.2.1 | 外部运行工具，不随项目分发 QEMU 程序；许可由其发行包提供 |

固件 SHA256：`8f67ffcb51092ed53f36ea9ac5add1dd760774ba112596edf43f27627814ee86`。摘要标识本项目实际运行文件；构建及运行命令见[环境说明](docs/environment.md)。参考基线日志与本项目日志分别保留在 `docs/demos/`，不把上游启动当作本项目功能完成证据。

## 后续组件的选择

后续文件系统阶段计划评估 rCore 第六章的 `easy-fs`，候选提交为 [`47bbec297476f0009b8b3ac99fc9fb11743bd837`](https://github.com/rcore-os/rCore-Tutorial-v3/tree/47bbec297476f0009b8b3ac99fc9fb11743bd837)，上游 GPL-3.0。M1 尚未包含该组件；实际接入后补充文件范围、改动、依赖与许可，不提前宣称文件系统已经实现。

## 本项目许可

本项目源码和新增教学文字使用 [GNU GPL v3](LICENSE)。预先采用该许可是为了与计划中的 GPL-3.0 组件兼容。OpenSBI 二进制及其他第三方材料保留自身许可；分发时同时保留相应授权文件。`Cargo.lock` 记录实际 Rust 依赖，后续引入依赖时同步更新本页。
