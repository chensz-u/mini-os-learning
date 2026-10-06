# 目录、路径与工作目录使用说明

本页描述当前目录开发版本的源码合同。实施与完整验证状态见[本轮记录](iterations/2026-10-05-directory-path-cwd.md)；接口细节见[系统调用 ABI](design/syscalls.md)和[目录设计](design/directory-path-cwd.md)。旧发布镜像的 Shell 不自动拥有这些新命令，构建也不自动改写已有手动磁盘中的程序。

## 进入目录并操作文件

在当前程序已写入的专用镜像中启动普通 Shell，看到 `mini-os>` 后逐行输入：

```text
mkdir work
cd work
writefile note.txt hello
cat ./note.txt
pwd
ls /work
mkdir sub
writefile sub/data.txt world
cat /work/sub/data.txt
rm sub/data.txt
rmdir sub
rm note.txt
cd /
rmdir work
```

`mkdir work` 输出 `mkdir: created work`；`writefile note.txt hello` 输出 `[writefile] note.txt bytes=5`；cat 输出原始 `hello`，不额外补换行；pwd 输出 `/work` 与换行，ls 输出 `note.txt 5`。创建 sub 后再执行 ls，目录显示 `sub/ 0`。rm 和 rmdir 成功分别输出 `rm: removed sub/data.txt`、`rmdir: removed sub`。Shell 还输出子进程退出记录，内建 cd 成功本身不输出文本也不启动子进程。

| 命令 | 参数与行为 |
| --- | --- |
| `cd [PATH]` | Shell 内建；无参数回根，仅接受一个路径，失败保持 cwd |
| `pwd` | 无参数；通过 getcwd 输出自身规范绝对路径 |
| `mkdir PATH...` | 一个或多个路径，逐项创建空目录；不支持 `-p` |
| `rmdir PATH...` | 一个或多个路径，逐项删除空且没有活进程 cwd 引用的目录 |
| `ls [PATH]` | 无参数列 cwd，一个参数列指定目录；文件为 `名称 字节数`，目录为 `名称/ 0` |
| `rm NAME...` | 既有参数形式不变，NAME 现接受普通文件路径 |
| `cat [file]`、`writefile <file> <text>` | file 接受路径；cat 无参数读 stdin，writefile 创建/截断普通文件 |

mkdir/rmdir/rm 对某项失败后继续处理其余项，任一操作或输出失败使程序非零退出，多个参数不是整体事务。错误输出形如 `rmdir: work: -39 (ENOTEMPTY)` 或 `ls: path: -20 (ENOTDIR)`；pwd 失败输出 `pwd: 错误码 (错误名)`。cd 多余参数输出 `[shell] usage: cd [PATH]`，路径错误输出 `[shell] cd: PATH: 错误码 (错误名)`。ls 只接受目录，普通文件参数返回 ENOTDIR。

## 路径与进程规则

`/a/b` 从根解析，`a/b` 从调用进程 cwd 解析。`.` 表示实际当前位置，`..` 读取真实父目录，根处仍为根；支持连续 `/` 和目录尾随 `/`。路径最多 255 字节，普通组件最多 27 字节，接受 ASCII 字母数字及 `._-`，目录最多 8 层。空路径、非法字符返回 EINVAL；路径、组件或深度超限返回 ENAMETOOLONG，绝不截断。引号和转义仍按既有 Shell 参数规则处理，文件系统名称不因引号而接受空格或中文。

不能用 `..` 绕过不存在或普通文件组件：`missing/../note.txt` 返回 ENOENT；`note.txt/../note.txt`、`note.txt/child`、`note.txt/` 返回 ENOTDIR。普通文件 OPEN/UNLINK/exec 用目录时 EISDIR；rm 不能删除目录，rmdir 对普通文件 ENOTDIR。rmdir 非空目录 ENOTEMPTY，优先于 cwd 忙的 EBUSY；空且任一活进程 cwd 持有的目录 EBUSY。`rmdir /` 返回 EBUSY，末级 `.`/`..` 返回 EINVAL。

cwd 绑定目录 inode 身份。fork 初始继承父 cwd，之后父子分别 chdir；exec 保留 cwd，失败 exec 也保留 cwd 和 fd。pwd 使用的 GETCWD 返回规范绝对路径，不写 NUL，容量不足 ERANGE 且不部分写入。根路径为 `/`。

裸程序名先查 cwd，仅名称不存在时查根目录，因此进入 work 后 `cat note.txt` 仍能调用根的 cat。含 `/` 的程序名只按路径解析，例如 `/cat /work/note.txt` 或 `../cat note.txt`，不回退。若 cwd 中已有同名目录或坏 ELF，直接报告错误，不改执行根目录的同名程序；不支持 PATH 环境变量搜索。

## 管道、重定向与内建 cd

子进程继承 Shell cwd，输入/输出路径按该 cwd 解析。下面在 `/work` 内执行：

```text
cat note.txt | upper > sub/upper.txt
cat < sub/upper.txt | wc
cat note.txt >> sub/upper.txt
```

普通目录不能作为 `<`、`>` 或 `>>` 的文件目标。cd 必须改变 Shell 自身 cwd，所以 `cd sub | cat`、`cat | cd sub`、`cd sub > should-not-exist` 都输出 `[shell] built-ins cannot run in pipelines or redirections`，在建立管道、创建重定向文件或启动任何阶段前拒绝，cwd 保持不变。

## 枚举、空间与镜像

ls 使用 READDIRAT 的类型字段，每页 16 项；内核每次最多允许 64 项。不显示内部 `..`，无排序保证；跨页不是快照，目录修改可能改变后续索引。旧 READDIR 仍只列根目录普通文件，与 cwd 无关，40 字节 FileInfo 不变。

全树最多 64 个命名文件与目录，根和内部父记录不计。单文件 1 MiB，总普通文件逻辑配额 24 MiB，子目录和删除但仍打开的文件按身份计一次。目录数据与索引消耗物理块，不计普通文件逻辑字节。df 的 STATFS V1 仍为 112 字节：visible_files 只计根普通文件，logical_bytes 计全树普通文件及删除打开对象；free_data_blocks/free_inodes 反映真实位图空闲量。

新内核直接使用旧平面镜像，既有文件无需重格式化；旧内核使用新目录树镜像不受支持。停止使用目标映像的 QEMU 后，`make fs-update` 保留用户子树和文件，仅更新根程序；根目录与程序同名时拒绝，更新失败原镜像不变。`FORCE=1` 的重建语义仍是清空，不能作为保留数据的升级方式。正常 shutdown 同步后的同镜像重启属于持久性合同，不保证突然断电、强停或磁盘故障恢复。

目录验证入口为 `make test CASE=T39`、`CASE=T40`、`CASE=T41` 和 `python3 scripts/test_directory_shell.py`。它们使用独立测试镜像，不应替代手动磁盘或旧轮验收证据；本轮是否通过、实际启动数和源码摘要以 iteration 为准。
