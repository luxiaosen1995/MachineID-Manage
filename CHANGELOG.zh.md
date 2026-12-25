# 更新日志

本项目的所有重要更改都将记录在此文件中。

格式基于 [Keep a Changelog](https://keepachangelog.com/zh-CN/1.0.0/)，
本项目遵循 [语义化版本](https://semver.org/lang/zh-CN/)。


## [3.0.2] - 2026-12-26

### 新增
- 显式 `inconsistent` 授权恢复通道：界面顶部常驻恢复告警卡提供一次确认的「恢复到写前快照」，命令行新增 `--restore <ID> --force-inconsistent`；覆盖前会把当前非预期原始字节（即使不是标准 GUID）落盘保存到 `rescue-snapshots/*.json` 现场保护；journal 未终结时禁止仅删报告掩盖现场。
- 结构化 IPC 错误契约 `CommandError`（含 `code`、`message`、可选 `status`/`currentGuid`），提权助手透传业务错误码，调用方不再把所有助手失败都归为「协议错误」。
- 分组备份工作台（「回滚点 / 手动备份 / 全部记录」筛选与关键词搜索、组内折叠写后详情）、基于 `radix-vue` 的无障碍基础弹窗 `BaseDialog`、轻量 toast 提示，以及 `DESIGN.md` 界面规范和合成契约夹具视口测试。

### 修复
- 恢复死锁与「只有写后记录」的孤儿快照被显示为 `X → X` 自指回滚卡的问题；孤儿记录改为单条「替换后记录」展示。
- `list_backups` 逐条重读磁盘的 O(N²) 性能问题与未严格倒序问题；主备份库损坏自动回读上一代 `.bak`（不覆盖主文件）；全局服务初始化失败不再被永久缓存。
- 提权助手挂起与孤儿执行风险：改用 `ShellExecuteExW` 监控子进程句柄，子进程提前退出立即报错；超时写入 `.cancel` 取消标记阻止迟到 UAC 执行；GUID/权限/同值/签名等预检在弹 UAC 之前完成。
- 移除强制 `target-cpu=x86-64-v3` 编译要求，避免无 AVX2 的老款 x64 处理器出现非法指令崩溃。

### 变更
- 事务一致性加强：随机生成预览只在 `committed` 后消费，UAC 取消或写前中止可在弹窗内原地重试；「当前值同值」与「目标即当前」按注册表原始字节比较；写前源值被外部改动时标记快照为「已中止未写入」而不是隐藏。
- 界面与布局：≥1280px 宽屏为最大 1600px 左右双栏工作台（仅列表区滚动），窄窗口紧凑流式；默认 `900×700` 首屏露出至少 2 条完整备份恢复按钮，最小 `700×500` 首屏露出首个恢复按钮；列表行有明确文字「恢复」按钮和「当前正在使用」等原因说明，去重同义徽章；`inconsistent` 锁定期间禁用新替换但保留手动备份，页脚显示红点「写入已锁定」。
- 构建与依赖收敛：`[profile.release]` 统一到根 `Cargo.toml`（thin LTO、`opt-level = "z"`、去符号，去掉 `panic = "abort"`），清理无效 Cargo 配置；卸载 `vue-router`、`@vueuse/core`、`tailwindcss-animate`、`tray-icon`、`lazy_static`、`anyhow` 等未用依赖与死代码；release 可执行文件从约 11.9 MB 降到约 7.0 MB。
- 所有非纯读取版本号的 Tauri 命令改为异步后台线程执行，避免阻塞主界面。

### 安全
- GitHub Actions 默认令牌权限收紧为 `contents: read`（仅发布任务单独授予 `contents: write`）。
- `.gitignore` 改为任意目录层级忽略运行时备份库、HMAC 密钥、`.reg` 注册表导出与本地 `.audit/` 审计产物，并扩充脱敏契约测试（禁止跟踪敏感文件与 Token/私钥特征扫描）。
## [3.0.1] - 2026-12-22

### 变更
- 质量门禁：CI 测试任务改用 `npm run test:coverage` 并执行阻断式覆盖率阈值；新增发布工作流的触发条件与质量闸门契约测试，以及文档命令和本地链接契约测试。
- 仓库文档：经盲化对照评估后将 `AGENTS.md` 精简为最小检查与验证规则；校正 `CONTRIBUTING.md` 的当前技术栈、命令与贡献流程；中英文 README 同步覆盖率命令和新版发行文件名。
- 本版本不包含应用运行时功能、依赖版本或数据格式变更；重新构建 Windows 安装包、MSI 与便携版以发布上述改动。

## [3.0.0] - 2026-12-21

### 升级说明

- v3.0.0 将产品重新定位为 MachineGuid 事务管理器。首次使用前请自行做独立系统备份；恢复 `MachineGuid` 不能恢复 Windows 激活、软件许可、应用缓存的设备指纹、厂商服务端设备绑定或企业策略。
- 普通安装的数据目录改为 `%LOCALAPPDATA%\MachineID-Manage\data`；便携版只有在可执行文件旁存在显式 `portable.mode` 时才使用 `.data`。
- 启动时会尽力把可执行文件旁旧版 `.data/backups.json` 中的合法记录导入新存储。旧记录按保存的 GUID 字符串重建（不是旧版注册表原始字节），并用本机新的 HMAC 密钥签名，原文件保留不动。

### 新增
- 机器码替换/恢复事务：写前保存并校验原始注册表快照（SHA-256）、操作日志、读回确认与补偿回滚。
- 启动崩溃恢复，明确区分 `committed`、`rolledBack`、`inconsistent` 与中断状态。
- 后端签发的一次性随机 GUID 预览、不可变备份备注、导入导出，以及 `--restore <记录 ID>` 命令行恢复。
- 每条新备份增加本地 HMAC-SHA256 认证；随机 256 位密钥仅以受 DPAPI 保护的 `integrity.key` 密文保存。
- 最小权限 `--elevated-helper`：每次确认写入只接受一条五分钟有效的签名请求，并校验原值与已签名快照后才访问 HKLM。
- 新增 `--backup`、`--generate`、`--replace <GUID>` 命令行模式，与 `--restore` 共用同一事务核心。
- Rust 注册表抽象与故障注入测试；Playwright 浏览器冒烟测试与阻断式 CI。
- 启动时尽力导入可执行文件旁的旧版 `.data/backups.json` 记录；原文件保留不动，旧文件损坏不会阻止启动。

### 变更
- 普通安装的数据目录改为 `%LOCALAPPDATA%\\MachineID-Manage\\data`；便携模式必须存在显式 `portable.mode` 标记。
- 删除未使用的第二套 DDD 分层、失效 BDD 和空转测试；通过共享序列化夹具统一 Rust↔TypeScript 的 camelCase 契约。
- 改用 ESLint flat config，质量/安全/测试任务改为阻断发布，移除未使用的 Tauri shell 插件及权限。
- 主界面不再以管理员身份重启，普通权限界面只为单次写入弹出 UAC helper；后台仍会再次校验权限。
- 升级存在漏洞的 npm/Rust 传递依赖，使 `npm audit --audit-level=high` 与 `cargo audit` 通过。

### 安全
- 从当前代码树删除被跟踪的机器码备份文件，并重写公开历史，将相关 blob 从可达分支与标签中清除；全部标签同步重写。

## [1.4.0] - 2026-01-28

### 新增
- 针对Windows、macOS和Linux的平台特定机器码管理模块
- 权限检查和管理系统
- 管理员重启功能以提升权限
- 全面的兼容性文档（COMPATIBILITY_FIXES.md、COMPATIBILITY_REPORT.md）
- AI代理开发指南（AGENTS.md）

### 变更
- **重大变更**：从 Tauri 1.x 迁移到 Tauri 1.5 以解决依赖兼容性问题
- 使用官方 Tauri Action 重构 GitHub Actions 工作流
- 更新前端UI，改进对话框和样式
- 增强机器码读写操作，改进错误处理
- 优化构建配置以实现跨平台兼容性

### 修复
- 修复 GitHub Actions 工作流 YAML 语法错误
- 通过禁用LTO优化解决macOS构建问题
- 通过降级到v0.17.0并使用git源修复cookie依赖问题
- 修复Windows注册表权限处理
- 在GitHub Actions中添加cargo clean步骤以解决缓存问题

### 技术改进
- 更新Cargo依赖以获得更好的兼容性
- 改进Tauri配置和功能
- 增强平台特定代码组织
- 更好的国际化支持（i18n）
- 优化前端代码结构和性能

### 文档
- 添加全面的功能兼容性矩阵
- 更新安装和使用说明
- 添加安全注意事项和最佳实践
- 改进项目结构文档

## [1.3.7] - 上一版本

### 新增
- 初始稳定版本
- 基础机器码管理功能
- 备份和恢复功能
- 随机GUID生成
- 自定义机器码替换

---

[1.4.0]: https://github.com/luxiaosen1995/MachineID-Manage/releases/tag/v1.4.0
[1.3.7]: https://github.com/luxiaosen1995/MachineID-Manage/releases/tag/v1.3.7
[3.0.1]: https://github.com/luxiaosen1995/MachineID-Manage/releases/tag/v3.0.1
