# L14：同一映像重启后仍读到文件

问题：怎样区分“内存中还保留着数据”和“数据已经保存到映像”？前置为第 18—19 章，基线为 M3 `lesson-21`。只操作测试映像，正常体验映像与自动测试映像分开。

## 准备与自动两次启动

```sh
REPO_DIR="$(pwd)"
git status --short
git tag --list lesson-21
git worktree add --detach ../mini-os-L14 lesson-21
cd ../mini-os-L14
make test CASE=T11
cat tests/logs/T11-boot1.log
cat tests/logs/T11-boot2.log
cat build/T11-persistence.json
grep -nE 'T11|boots|SAME IMAGE|sha256' scripts/test.py tests/cases.json
```

记录映像 `build/test-T11.img`、第一启动的 bytes=14、第一次正常 shutdown、第二启动的 `[cat] persisted-2026`、第二次正常 shutdown，以及摘要相等。两次启动间没有调用 packer；同路径被重建并不算使用同一份映像。

## 自己输入的补充观察

在该独立 worktree 运行 `make run`，进入 shell 后输入 `writefile student.txt hello`、`cat student.txt`、`shutdown`。回到 Linux 提示符再 `make run`，输入 `cat student.txt`、`shutdown`。记录两次使用同一 `build/fs.img`；普通启动只在第一次缺少它时创建。

read 只在第二次真正重新挂载后获取数据。close/exit/shutdown 刷新块缓存，QEMU writethrough 把块写到宿主映像；不能在中间运行 `make fs-image FORCE=1`，该命令会清空旧数据。若后续练习需要保留映像，先复制到自己的备份位置再删除 worktree。

解释题：两次摘要相等是否足以证明保存的文字正确？不够，错误文字也可能得到相等摘要。内容由第二次 cat 断言验证；摘要相等额外检查第二次只读未更改映像。参考 [solution.md](solution.md)。

讲给老师：“我结束第一次模拟机，再挂载同一映像读取；没有重新生成磁盘。文字和字节数均匹配，只读后摘要不变。证据是正常关闭后的保存，不是断电恢复。”

## 恢复

本项只改变该 worktree 的生成映像，不改源码。

```sh
git diff --exit-code
cd "$REPO_DIR"
git worktree remove ../mini-os-L14
```
