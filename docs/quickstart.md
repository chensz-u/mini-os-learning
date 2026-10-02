# 当前版本快速复现

本页帮助第一次进入项目的学生完成“检查环境 → 启动 shell → 跑机制测试”。编辑在 Windows/VS Code，以下命令在 Linux/WSL2 终端执行；不要在 `mini-os>` 提示符下输入 make 或 cargo。固定环境准备见[环境说明](environment.md)。

## 取得对应源码

```sh
git clone https://github.com/chensz-u/mini-os-learning.git
cd mini-os-learning
git tag --list
git status --short
make doctor
```

私有仓库需要访问权限。体验当前改进使用 `v0.4.0`；阅读原 M3 教材使用 `v0.3.0` / `lesson-14`—`lesson-21`；M1/M2 教程分别要求 `v0.1.0`、`v0.2.0`，通过独立 worktree 切版本以保留自己的修改。标签共用里程碑最终源码，不代表逐章增加一份内核。

## 第一次启动用户 shell

```sh
make run
```

构建内核和用户 ELF，若缺少 `build/fs.img` 则打包一个专用映像，已有映像保持。看到 mounted image、user mode ready 和 `mini-os>` 后输入：

```text
help
hello
sum 10 20
writefile student.txt hello
cat student.txt
shutdown
```

hello 刻意退出 7；sum 输出 30；writefile 报 bytes=5，cat 读 hello。shutdown 正常刷新并返回 Linux 终端。再次 `make run` 后 `cat student.txt` 仍读到 hello。正常启动不会把已有磁盘重新格式化；若更新源码后已有映像内程序仍是旧版，可以先正常 shutdown，再执行 `make fs-update` 更新程序并保留自己的文件。

## 跑自动验收

```sh
make fmt
make host-test
make docs
make test
cat build/results.json
```

host-test 包含纯逻辑、文件/更新、运行器与构建产物回归；QEMU 用 T01—T13 与 P01 检查机器上的执行，具体结果以这次命令输出为准。每条命令成功都不能替代下一类检查。单 CASE 运行可缩小问题：

```sh
make test CASE=T08
make test CASE=T09
make test CASE=T10
make test CASE=T11
make test CASE=T12
make test CASE=P01
```

T08 页预算耗尽恢复与同地址隔离，T09 合法/非法跨页及保护异常，T10 六轮 fork/exec/wait，T11 同映像两次启动，T12 自动输入 shell，P01 检查父先退出的孤儿处理。T02 是预期 panic；T07 持续运行到三秒观察窗口，由宿主终止并按 observed-live 检查。手动 T07 用 `Ctrl+a` 后 `x` 退出 QEMU。

## 文件映像与故障记录

`make fs-image` 单独生成 `build/fs.img`，已有文件返回非零拒绝。确实要清掉已有数据重建时，用 `make fs-image FORCE=1`；等价的打包脚本入口为 `python3 scripts/fs_image.py --apps build/fs-apps --force`。只重建项目专用映像，先保留需要的文件。T11/T12/T13 使用各自 `build/test-*.img`，不覆盖手动体验映像。

失败时保存 CASE、commit、第一条错误与 `tests/logs/` 中对应日志，文件问题还记录实际映像名。`build/results.json` 只反映最近一次 test 调用，单项结果不是全套验收。不要从仓库已有演示日志推断自己运行已成功。

下一步按[教程索引](index.md)学习；完整演示见 [M3 shell 与文件](demos/m3-shell-and-files.md)，源码/错误位置见[故障排查](troubleshooting.md)。
