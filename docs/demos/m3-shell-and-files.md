# M3 演示：地址空间、进程、文件与用户 shell

使用 M3 `v0.3.0` / `lesson-21`，运行终端为 Linux/WSL2，目标 QEMU `virt` 单核。先 `make doctor`；已有个人修改时在独立 worktree 运行。本页的日志附件是该版本实际记录，复现时仍须检查自己生成的日志。

## 先展示内存机制

```sh
make test CASE=T08
make test CASE=T09
```

T08 先显示受控页预算耗尽、释放恢复零页，再运行同 VA 的 A/B，分别重读 111、222。T09 对合法跨页输出 OK、返回 2；从实验页跨进洞返回 -14；用户直接读内核页产生 cause=13，peer 随后继续并完成。

讲述：“每个进程有独立用户物理页与根页表；权限检查由 CPU 做，内核读写用户参数还要查整段范围。页耗尽实验保留 64 KiB 预算，并非占满全部 RAM。”实际记录见 [隔离日志](m3-isolation.log)、[保护日志](m3-protection.log)。

## 展示进程生命周期

```sh
make test CASE=T10
make test CASE=P01
```

T10 六轮父子：子 fork 得 0、修改独立数据、exec 新程序退出 23，父 wait 得 23 并仍读自己的 55；每轮恢复父页数基线，最后所有页归零。P01 检查父先退出时，子不被错误当成自己的子进程，wait 无子返回 -10，并在孤儿退出时回收。

讲述：“exit 释放用户页并留下退出记录，wait 再回收表项。父已退出的孤儿无收养进程，标记 orphan 后退出自动回收。”实际 T10 记录见[进程日志](m3-processes.log)；P01 记录见[孤儿日志](m3-orphans.log)，本次复现输出在 `tests/logs/P01.log`。

## 同一映像启动两次

```sh
make test CASE=T11
cat tests/logs/T11-boot1.log
cat tests/logs/T11-boot2.log
cat build/T11-persistence.json
```

runner 在两次启动之前只创建一次 `build/test-T11.img`，第一次写 persistent.txt= `persisted-2026` 并正常 shutdown；第二次从该映像 cat 相同文字并 shutdown。写入 14 字节与读取文字都要出现，两次写后/读后摘要要求相等。

讲述：“第二次重新挂载已保存的映像，不能在中间重新生成。close/exit/shutdown 刷新 easy-fs 缓存，QEMU 用 writethrough；这里验收正常关闭持久保存。”实际记录见[两次启动日志](m3-persistence.log)和[摘要记录](m3-persistence.json)。

## 手动演示用户命令行

```sh
make run
```

等 `mini-os>` 后逐行输入：

```text
help
hello
sum 10 20
sum nope 20
cat missing.txt
writefile student.txt hello
cat student.txt
unknown
fault
hello
shutdown
```

hello 刻意退出 7，sum 有效结果 30；错误参数与缺文件分别报错，提示符继续。未知命令 exec 失败后以 127 退出；fault 被终止为 -11，后一个 hello 仍执行。help 是内建名单，不冒充目录查询。

讲述：“shell 本身在用户态，除内建命令外先 fork，再让子从文件系统 exec；父 wait 后继续输入循环。sum 与 cat 是文件里的 ELF，不是内核里替用户算的假输出。”

自动版 `make test CASE=T12` 还检查空行、求和溢出、用法、fscheck、坏 ELF/data exec、退格和超长行恢复，实际记录见 [Shell 日志](m3-shell.log)。每条输入在 shell ready 后发送；直接在准备阶段抢先投喂可能丢失最初字节。

## 演示结束与证据限制

`shutdown` 正常返回宿主；卡住用 QEMU `Ctrl+a` 后 `x`，这次不能记为正常关闭持久性通过。通过字样必须与当前具体断言一起解释。完整验收运行 `make test`，结果在 `build/results.json`；已发布日志是参考，不替代本地复现。

M3 没有多核、浮点上下文、COW、子目录、管道、重定向、GUI、网络、完整 POSIX 或突然断电恢复。镜像里的数据只是专用教学内容。
