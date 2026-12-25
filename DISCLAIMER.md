# 免责声明 / Disclaimer

**[English](README.md)** | **[中文](README.zh-CN.md)**

**最后更新 / Last Updated**: 2026-12-25

---

## 重要声明 / Important Notice

### English

MachineID-Manage is provided "as is" without any warranties, express or implied. The developers and contributors make no representations or warranties regarding the accuracy, reliability, or completeness of the software.

**By using this software, you acknowledge and agree that:**

1. **Use at Your Own Risk**: You understand that modifying system registry values, including MachineGuid, carries inherent risks. Any changes you make are solely at your own risk.

2. **No Warranty**: The software is provided without warranty of any kind. The developers disclaim all warranties, express or implied.

3. **No Liability**: In no event shall the developers or contributors be liable for any damages arising from the use of this software.

4. **System Impact**: Modifying MachineGuid may affect Windows activation, software licensing, system identification, and other critical system functions.

5. **Backup Responsibility**: You are solely responsible for creating and maintaining backups of your system and data before using this software.

6. **Elevation Privileges**: The main interface runs without elevation, but each registry write requires approving one Windows UAC prompt (or a machine policy that restricts such elevation). Ensure you understand the implications before approving UAC.

### 中文

MachineID-Manage 按"原样"提供，不作任何明示或暗示的保证。开发者和贡献者对软件的准确性、可靠性或完整性不作任何陈述或保证。

**使用本软件即表示您确认并同意：**

1. **风险自担**: 您理解修改系统注册表值（包括 MachineGuid）存在固有风险。您进行的任何更改均由您自行承担风险。

2. **不提供保证**: 软件不提供任何形式的保证。开发者否认所有明示或暗示的保证。

3. **不承担责任**: 开发者或贡献者对于因使用本软件而产生的任何损害不承担任何责任。

4. **系统影响**: 修改 MachineGuid 可能会影响 Windows 激活、软件许可、系统识别和其他关键系统功能。

5. **备份责任**: 在使用本软件之前，您有责任创建和维护系统及数据的备份。

6. **提权授权**: 主界面无需整体提权，但每次修改注册表值都需要您批准一次 Windows UAC 授权（受系统策略限制的环境除外）。批准前请了解其影响。

---

## 使用限制 / Usage Restrictions

### English

- This software is intended for use on Windows operating systems only.
- You must have administrator privileges to modify registry values.
- Modifying MachineGuid should only be done after understanding the potential consequences.
- This software is not affiliated with, endorsed by, or sponsored by Microsoft Corporation.

### 中文

- 本软件仅适用于 Windows 操作系统。
- 您必须具有管理员权限才能修改注册表值。
- 只有在了解潜在后果后才应修改 MachineGuid。
- 本软件与 Microsoft Corporation 无关，未经其认可或赞助。

---

## 隐私说明 / Privacy Statement

### English

MachineID-Manage does not upload telemetry or personal data to remote servers. All registry backup data is stored locally on your machine (and may contain historical MachineGuid values of your computer).

- Backups and integrity metadata are stored locally in `%LOCALAPPDATA%\\MachineID-Manage\\data` (or `.data` beside the executable in portable mode).
- No data is sent to any remote servers.
- No analytics or tracking of any kind is implemented.

### 中文

MachineID-Manage 不会向远程服务器上传遥测或个人数据。所有备份数据均保存在您的本地机器上（内容包含您电脑的历史 MachineGuid，请自行妥善保管导出文件）。

- 备份与完整性元数据仅保存在本地 `%LOCALAPPDATA%\MachineID-Manage\data`（便携版为可执行文件旁的 `.data`），可能包含本机历史 MachineGuid。
- 不会向任何远程服务器发送数据。
- 不实施任何分析或跟踪。

---

## 第三方软件声明 / Third-Party Software

### English

MachineID-Manage uses the following third-party software:

- **Tauri**: Licensed under MIT and Apache 2.0
- **Rust**: Licensed under Apache 2.0 and MIT
- **winreg (Rust crate)**: Licensed under MIT

See [Cargo.toml](src-tauri/Cargo.toml) for full dependency details.

### 中文

MachineID-Manage 使用以下第三方软件：

- **Tauri**: MIT 和 Apache 2.0 许可证
- **Rust**: Apache 2.0 和 MIT 许可证
- **winreg (Rust crate)**: MIT 许可证

查看 [Cargo.toml](src-tauri/Cargo.toml) 了解完整的依赖详情。

---

## 变更声明 / Changes to This Disclaimer

### English

We reserve the right to modify this disclaimer at any time without notice. Your continued use of the software constitutes acceptance of any changes.

### 中文

我们保留随时修改此免责声明的权利，恕不另行通知。您继续使用本软件即表示接受任何更改。

---

## 联系方式 / Contact

如果您对本免责声明有任何疑问，请通过以下方式联系我们：

- **GitHub Issues**: [https://github.com/luxiaosen1995/MachineID-Manage/issues](https://github.com/luxiaosen1995/MachineID-Manage/issues)

---

**您使用 MachineID-Manage 即表示您已阅读、理解并同意本免责声明的全部条款。**

*By using MachineID-Manage, you acknowledge that you have read, understood, and agree to be bound by all terms and conditions of this disclaimer.*