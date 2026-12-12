# axcpu 0.2.2 本地副本

来源为已锁定的 crates.io axcpu 0.2.2 包；包内 `.cargo_vcs_info.json` 指向上游提交 `92fd5345aa68938f8796302984e9b69838c85c8a`。作者和原 Cargo 元数据保留。上游仓库为 https://github.com/arceos-org/axcpu 。

Cargo.toml 声明许可 `GPL-3.0-or-later OR Apache-2.0 OR MulanPSL-2.0`。本副本按其中 Apache-2.0 选项使用，附 `LICENSE.Apache2` 标准许可文本（与固定 ArceOS 子模块中的文本相同）。依赖包原本未附独立许可证文件，未将 MiniOS 代码作者写为上游作者。

本地功能修改仅在 `src/trap.rs` 和 `src/riscv/trap.rs`：增加用户同步异常回调，并按 trap 来源分流；增加 `SYSCALL_FRAME` 可变返回现场回调，让 exec 成功直接返回新程序入口，失败返回旧 ecall 后续位置。原 `SYSCALL` 回调与其他调用编号保持不变。其他架构未接入对应回调，不能宣称跨架构完成。版本号不变，主迁移 Cargo.lock 将来源明确改为本地 path，其他依赖版本不升级。

原包各文件 SHA256 保存在本轮证据 `axcpu-original.json`；最终清单记录整个副本。完整 ArceOS 模块修改另由 `migration/arceos/patches/arceos.patch` 分发，不混在这个 crate 中。
