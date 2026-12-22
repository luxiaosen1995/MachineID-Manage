# 更新日志

本项目的所有重要更改都将记录在此文件中。

格式基于 [Keep a Changelog](https://keepachangelog.com/zh-CN/1.0.0/)，
本项目遵循 [语义化版本](https://semver.org/lang/zh-CN/)。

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
