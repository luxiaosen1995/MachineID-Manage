# 安全政策

## 报告安全问题

- 请通过 GitHub Security Advisories（本仓库 Security 标签页的 **Report a vulnerability**）私下提交漏洞细节；若该入口未开启，可先开一条不含漏洞细节的普通 Issue，请维护者提供私下沟通方式。
- **不要**在公开 Issue 中直接粘贴可利用的漏洞利用代码、真实机器码备份文件、`integrity.key` 内容或真实 GUID 导出包。
- 报告请包含：影响版本、复现步骤、影响范围（注册表写入、备份文件、提权助手通信等）与最小复现材料（用合成 GUID 与脱敏路径）。
- 响应为社区维护的尽力支持（best-effort），不作固定时限承诺；修复版本发布后会在 Release 说明中注明。

## 安全机制与边界

| 机制 | 说明 |
| --- | --- |
| 窄权限提权 | 主界面保持普通权限；写注册表前弹出一次 UAC，由 `--elevated-helper` 短进程完成单次写入 |
| 写前快照与回滚 | 每次写入前先落盘并校验当前原始值快照，写后读回确认，失败按 journal 状态机回滚或报告 |
| 备份完整性 | `backups.json` 每条记录带 SHA-256 与本地 HMAC-SHA256；密钥文件由 DPAPI `CRYPTPROTECT_LOCAL_MACHINE` 保护（设计取舍见 README） |
| 导入校验 | 外部导入包先逐条校验格式与校验和，确认后以本机密钥重签名；不会把导入内容直接写入注册表 |
| 自动化门禁 | CI 阻断执行 `cargo audit`、`npm audit --audit-level=high`、Clippy `-D warnings`、单元与 E2E 测试 |

边界说明：本地 HMAC 密钥保存在本机用户数据目录中，用于检测篡改与跨安装误用；它不能防御已经能以同一 Windows 用户（或管理员）身份在你机器上执行任意代码的攻击者。

## 用户安全建议

1. 只从本仓库 Releases 下载；**当前安装包未做代码签名（Authenticode 未签名）**，SmartScreen 提示属已知事实，请核对 Release 附带的 `SHA256SUMS.txt`。
2. 修改 `MachineGuid` 前建议另建系统还原点或备份重要授权软件数据——本工具只备份 `MachineGuid` 注册表值本身。
3. 不要手工编辑或删除 `integrity.key`、`backups.json`、`operation.json`；数据目录位于 `%LOCALAPPDATA%\MachineID-Manage\data`（便携版位于可执行文件旁的 `.data`）。
