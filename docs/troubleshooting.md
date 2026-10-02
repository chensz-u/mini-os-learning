# 故障排查

先记下所用标签、Linux 版本、工作目录、执行命令和第一条关键错误，再运行 `make doctor`。保留完整日志便于复核，分享时删去不相关的个人路径或凭据。

| 现象 | 定位步骤 | 修复方向 |
| --- | --- | --- |
| `make`、QEMU 或 objcopy 找不到 | 在 Linux 中执行 `make doctor` | 按[环境说明](environment.md)安装对应 Linux 包；Windows PATH 的工具不代替 Linux 工具 |
| Rust 版本不是 1.85.0 | 在仓库根执行 `rustc --version`、`rustup show active-toolchain` | 核对 `rust-toolchain.toml`，使用 rustup 安装该版本 |
| `can't find crate for core` | `rustup target list --installed` | 为 `1.85.0` 安装 `riscv64gc-unknown-none-elf`，不要把宿主 Windows 目标当成内核目标 |
| rustup 下载失败 | 保留失败 URL、TLS 或网络错误，确认 `rustup --version` | 检查 Linux 网络及已有镜像配置，再重试原版本；不要同时升级 Rust 和 QEMU |
| 固件缺失或 SHA256 不符 | `sha256sum bootloader/opensbi-riscv64.bin` | 从本版本重新取得固件及授权文件，摘要对照[环境表](environment.md) |
| 只有 OpenSBI 欢迎信息 | `make build CASE=T01`，检查 `build/kernel.bin`；对照入口和 loader 地址 | 两处应为 `0x80200000`；不能把固件启动当成自己的内核启动 |
| QEMU 停住，没有 Linux 提示符 | 确认是否使用 `make debug` | 调试模式含 `-S`，需要 GDB 执行 `continue`；普通运行卡住按 `Ctrl+A`、`X` |
| T01 出现 panic 或测试超时 | 查看 `tests/logs/T01.log` 或异常中的完整输出 | 回看最近修改，检查栈、BSS 和 SBI；先修 T01 再扩展功能 |
| T02 显示 `KERNEL PANIC` | 同时检查 `intentional T02` 和正常完成标记缺席 | 这是本场景预期诊断；用 `make test CASE=T02` 检查完整约束 |
| 栈顶地址变化 | 用 `riscv64-linux-gnu-nm -n build/kernel.elf` 看栈符号 | 修改段尺寸后地址可能变化，检查栈容量、范围和 `sp`，不要只改预期文字 |
| `make run` 出现 `case=shell` | 查看所用版本和 Makefile 的默认 CASE | 当前 M3 会进入用户 shell；历史 M1/M2 使用显式 `CASE=T01`，没有交互 shell |
| GDB 无法连接 1234 | 保持 `make debug CASE=T01` 所在终端运行 | 在另一 Linux 终端连接 `target remote :1234`，核对端口是否被占用 |
| M3 提示没有文件系统或挂载失败 | 核对 `build/fs.img` 是否由本项目 packer 创建 | 使用 `make fs-image` 创建专用映像；已有数据先保存，重建才使用 `FORCE=1` |
| 新源码的命令仍表现为旧版本，或 `ls` 不存在 | 检查已有 `build/fs.img` 中的程序；新内核不会自动替换磁盘中的旧 ELF | 在对应 shell 中 `shutdown`，然后执行 `make fs-update` 保留用户文件并更新程序；再 `make run`。若提示同名普通数据文件冲突，先另行保存并处理冲突，详见 [v0.4 说明](updates-v04.md) |
| 运行器缺少 shell 首条输出 | 查看 `tests/logs/T12.log` 的首次提示符 | 使用本版本等待 shell ready 的脚本；避免在固件初始化之前输入 |
| T07 三秒后返回宿主 | 查看 peer、tick 和 `RESULT T07 observed` | 这是持续循环场景的受控终止，必须同时满足规定输出 |

## 区分构建和运行问题

`cargo` 报语法或类型错误时，QEMU 尚未开始；`objcopy` 失败说明 ELF 到裸二进制的步骤未完成；固件有输出而内核没有输出时，再检查加载地址和执行路径。测试因超时失败时也要看输出停在哪一行，超时只是观察结果，不是根因。

## 最小恢复检查

在保存练习修改后，将本次改动逐项对照原版本。不要用 `git reset --hard` 删除尚未保存的工作。检查命令在仓库根目录执行：

```sh
make doctor
make host-test
make test CASE=T01
make test CASE=T02
```

若恢复运行仍失败，反馈第一条错误和 `tests/logs/` 中的对应日志。没有实际结果时，说明哪一步未运行，避免将“编译成功”记录成“系统运行通过”。
