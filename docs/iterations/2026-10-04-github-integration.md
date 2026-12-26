# 2026-10-04 累计改进集成核对

用户在本地验收完成后授权上传 GitHub，并在检查通过后合并。本次集成包含此前未提交但已实际验收的生命周期测试、T17/T18 验收器、Frame 失败回滚、COW/按需堆、sbrk 修复和独立内核地址空间。不会创建 Release、移动历史标签或改变仓库私有属性。

## 源码与验证边界

集成前远程 main 与本地 feat/v04 的基线均为 `dcaa45bae62611e40967f2fd9b78bd622b2ab71d`。262 个源码/文档文件逐字节匹配前轮 delivery-source-manifest，没有把新的无关修改混入。其后只更新 README、CHANGELOG、验证入口和本记录，内核与用户程序未改变。记录和原始证据在本地 `.local-evidence/github-integration-2026-10-04/`；该目录不上传。

默认完整实际验收为 T01—T29/P01 共30场景，T14千轮、T18八轮、T19两遍完整矩阵。T19实测18/20分配，152真实失败、8成功边界、160恢复；T21非空undo和元数据失败回收保留。54 Rust/32 Python、格式、文档检查通过。12次 eager/COW 对照、六会话旧镜像升级和正常Shell的cowdemo/heapdemo/vmstat通过。原始执行、开发失败及明确限制见[内核地址空间记录](2026-10-04-kernel-address-space.md)；本次以源码hash复核这些结果，不将历史日志冒充新启动。

用户页表只有用户页和两页U=0过渡；内核Sv39分段RX/R/RW-NX并设guard。目标系统实际保护异常及整数现场测试已验证。用户任务结束后Frame恢复内核表常驻9页、实际堆精确回基线；单核、共用栈、内核不抢占等限制保持。普通Shell没有私有故障注入/保护探针程序，最终普通构建仍保留。

## 上传安全核对

已核对当前账号为仓库所有者，仓库为私有。候选文件总量不足1MiB，没有新增大文件；磁盘、运行日志、Cargo产物和`.local-evidence`均被忽略，不纳入提交。原始手动fs.img保持SHA256 `05e3470688980223d43a202ef893a7c06d26005d7b212945b6825c11676d465d`。

对候选文件做敏感文件名及凭据模式扫描，未检出私钥、GitHub/AWS/Slack/OpenAI凭据、带口令URL或高置信赋值密钥。gitleaks不可用，此检查不是完整秘密检测保证。第三方来源与许可继续保留在[THIRD_PARTY](../../THIRD_PARTY.md)，没有加入新的上游代码或个人数据镜像。

GitHub通过功能分支和PR集成，按目标提交等待CI，不强制绕过失败检查。远程状态以[仓库Actions](https://github.com/chensz-u/mini-os-learning/actions)及PR实际结果为准；本记录的本地通过不能代替远程通过。最终PR URL、合并SHA和检查结论另存本地session_summary与集成证据，避免提前声称合并。
