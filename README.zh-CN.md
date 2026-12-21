<p align="center">
  <img src="./assets/readme/banner.png" width="100%" alt="MachineID-Manage —— Windows 机器码管理器">
</p>

<div align="center">

[![Release](https://img.shields.io/github/v/release/luxiaosen1995/MachineID-Manage?style=flat-square)](https://github.com/luxiaosen1995/MachineID-Manage/releases/latest)
[![CI](https://img.shields.io/github/actions/workflow/status/luxiaosen1995/MachineID-Manage/release.yml?branch=master&label=CI&style=flat-square)](https://github.com/luxiaosen1995/MachineID-Manage/actions/workflows/release.yml)
[![License: MIT](https://img.shields.io/badge/License-MIT-green?style=flat-square)](./LICENSE)
[![Windows x64](https://img.shields.io/badge/Windows%20x64-10%2F11-0078D6?style=flat-square)]()
[![Rust + Tauri 2 + Vue 3](https://img.shields.io/badge/Rust%20%2B%20Tauri%202%20%2B%20Vue%203-2C3E50?style=flat-square)]()

[English](README.md) | **简体中文**

</div>

---

## 1. 它是什么

MachineID-Manage 是一款 Windows 机器码管理器。它可以保存当前机器码、生成新的机器码、手动填入指定机器码，也可以随时切换回之前保存的机器码或恢复原值，不用手动翻注册表。它管理的值是 Windows 的 `MachineGuid`（`HKLM\SOFTWARE\Microsoft\Cryptography\MachineGuid`），使用 Rust、Tauri 2 和 Vue 3 构建。

- **保存。** 点一下「备份」就能保存当前机器码，可填写备注；可以保留多份记录，也可以导出留档。
- **生成或填入。** 可以随机生成一个新的 UUID v4 机器码，也可以填入指定的 GUID。
- **切换与恢复。** 从备份列表选择任意一条记录，就能切换回那个机器码；也可以恢复最初保存的原值。
- **自动保护。** 每次修改前都会重新保存并校验当前值；写入后会读回确认，失败则自动回滚到原始值。确认不了当前状态时会停下来并明确提示，不会假装成功。
- **普通权限即可使用。** 查看、复制和备份都不需要管理员权限；每次真正修改时只需确认一次 UAC 提权。
- **只专注机器码。** 它只管理机器码这一个值，不处理 Windows 激活、第三方软件授权、应用缓存的设备指纹或企业策略；修改前请自行另做系统备份。

> 开发说明：本项目有 AI 参与开发，按原样提供，不作任何保证。真实注册表写入只在开发期的一台 Windows 11 x64 测试机上验证过；修改 `MachineGuid` 前请自行做独立系统备份。详见 [DISCLAIMER.md](./DISCLAIMER.md)。

## 2. 功能一览

| 能力 | 实际行为 |
|---|---|
| 读取当前机器码 | 从 64 位注册表视图把 `MachineGuid` 当作标准 `REG_SZ` 读取并显示。 |
| 复制 | 一键复制界面显示的机器码到剪贴板。 |
| 手动备份 | 每次点击都生成一条新的、经过校验的原始快照，可填写备注；之前存过同一个 GUID 也不会跳过新的写前影像。 |
| 备份列表 | 显示每条记录是否完整、可恢复、是否等于当前值；支持备注、删除、导出和导入。 |
| 随机生成 | Rust `OsRng` 生成 UUID v4（版本位和变体位正确）；预览由后端保存，五分钟过期且只能使用一次。 |
| 自定义替换 | 接受标准带连字符的 GUID，拒绝全 0、全 F 占位值以及等于当前值的目标，然后执行完整事务。 |
| 恢复备份 | 先校验所选记录，再保存当前值的新快照，然后用同一事务恢复原来的值类型和字节。 |
| 完整性与迁移 | 备份可导出为带校验和的传输包，并在另一套安装上导入；导入的记录通过校验后会以本机密钥重新签名。 |
| 崩溃恢复 | 启动时把中断的操作日志与实际注册表值对照；无法判断时锁定写入。 |

## 3. 工作原理

![MachineGuid 事务流程](./assets/readme/flow.png)

1. **写前快照。** 后端读取当前注册表值，把原始数据、值类型和注册表视图保存到数据目录。记录附带 SHA-256 摘要与 HMAC-SHA256 签名；必须先写入、重新读取并校验成功，才能接触 `HKLM`。
2. **签名提权。** 普通权限进程为单次操作启动 `--elevated-helper`；请求带签名、五分钟内有效。助手复核请求 HMAC、可信数据目录、原值与已签名备份，执行一次操作后退出。
3. **写入尝试。** 在操作锁内再次确认当前值仍等于抓取的原值，然后按原始值类型写入目标。若当前值已被其他程序改动，直接中止。
4. **读回确认。** 再次读取注册表并与目标精确比较；不符或写入失败时，先回滚到原始字节并再次读回确认。
5. **日志与结果。** `operation.json` 记录 `prepared`、`write_attempted`、`committed` 以及回滚阶段。只有读回确认的目标才报告成功。

| 状态 | 含义 |
|---|---|
| `committed` | 读回已确认目标值。之后历史记录写入失败只作为警告，不会把已确认的注册表写入改判为失败。 |
| `rolledBack` | 写入或读回失败，但原始字节已经恢复并确认，注册表没有变化。 |
| `inconsistent` | 既无法证明值是原值，也无法证明是目标值。工具锁定写入，界面展示原值、目标值、实际值和备份 ID，不替用户猜测。 |
| `interrupted` | 提权助手的响应没有给出可用的事务状态，按未决结果处理；下次启动会对照日志与实际注册表值核对。 |

## 4. 快速开始

### 4.1 运行要求

| 项目 | 要求 |
|---|---|
| 系统 | Windows 10 或 11 x64。目前实机注册表验证只在 Windows 11 x64 上做过。 |
| 运行时 | WebView2 运行时；缺失时安装程序会使用引导程序补齐。 |
| 权限 | 启动界面、读取和备份都不需要管理员；每次写入由助手触发一次 UAC 确认。 |
| 分发 | 发行版由 GitHub Actions 构建。安装包没有代码签名，SmartScreen 可能提示；请核对 SHA-256 或自行从源码构建。 |

### 4.2 安装或运行便携版

从 [Releases](https://github.com/luxiaosen1995/MachineID-Manage/releases/latest) 下载。v3.0.0 的文件：

| 文件 | 用途 |
|---|---|
| `MachineID-Manage_3.0.0_x64-setup.exe` | NSIS 安装程序。 |
| `MachineID-Manage_3.0.0_x64_en-US.msi` | MSI 安装包。 |
| `MachineID-Manage_3.0.0_windows_portable.zip` | 便携包：内含可执行文件、`portable.mode` 与空的 `.data/` 目录。 |
| `SHA256SUMS.txt` | 上面三个文件的 SHA-256。 |

1. 安装版：运行安装程序，从开始菜单启动 MachineID-Manage。
2. 便携版：把 ZIP 解压到可写目录，运行 `MachineID-Manage_3.0.0_windows_portable/` 里的 `machineid-manage.exe`。`portable.mode` 标记会让程序把数据放在旁边的 `.data/`。
3. 可选：运行前用 PowerShell 核对下载文件：

   ```powershell
   Get-FileHash .\MachineID-Manage_3.0.0_x64-setup.exe -Algorithm SHA256
   Get-Content .\SHA256SUMS.txt
   ```

### 4.3 第一次使用

1. 启动后确认界面顶部显示的当前 `MachineGuid`。
2. 点击「备份机器码」生成一条经过校验的快照，可填写描述。第一次修改前建议顺手导出一次。
3. 使用「随机生成」或「自定义替换」。确认框会展示旧值、新值与备份位置；接受 UAC 后由助手完成这一次写入。
4. 需要时从备份卡片恢复。恢复本身也是一次事务，会先保存当前值。
5. 界面和备份备注是中文；命令行输出使用稳定的英文字段名。

### 4.4 从源码构建

| 依赖 | 版本 / 说明 |
|---|---|
| Node.js | `>=22.12.0`，来自 `package.json` 的 `engines.node` |
| Rust | stable 工具链，包含 MSVC 目标以及 `rustfmt` / `clippy` |
| Tauri 前置 | MSVC 生成工具、Windows SDK 与 WebView2，按 Tauri 2 的要求安装 |

```powershell
git clone https://github.com/luxiaosen1995/MachineID-Manage.git
cd MachineID-Manage
npm ci
npm run tauri:dev      # 开发窗口
npm run tauri:build    # 发布用 exe、MSI 与 NSIS 安装包
```

本地输出在 `target/release/machineid-manage.exe`、`target/release/bundle/msi/` 和 `target/release/bundle/nsis/`。发布构建完成后运行 `pwsh -File scripts/create-portable.ps1` 可在本地生成便携 ZIP。

## 5. 命令行

同一个可执行文件不打开窗口也能调用同一套事务核心：

| 命令 | 是否改注册表 | 行为 |
|---|---|---|
| `machineid-manage.exe --backup [描述]` | 否 | 创建一条经过校验的手动备份，输出 `backupId`、`guid`、`sha256`。 |
| `--generate [描述]` | 是，经 UAC | 请求后端预览并把这一个 UUID v4 通过事务写入。 |
| `--replace <GUID> [描述]` | 是，经 UAC | 校验目标 GUID 后执行事务替换。 |
| `--restore <备份记录 ID>` | 是，经 UAC | 校验记录、为当前值拍快照并恢复备份值。 |
| `--help`、`-h` | 否 | 打印用法。 |
| `--elevated-helper <请求文件>` | 是，提权 | 内部 UAC 助手入口，不要手动调用。 |

事务命令输出 `status: <TransactionStatus>`、`previousGuid`、`newGuid`、`message`，以及可能的 `warning` 行。`--generate` 生成的预览只能使用一次且五分钟过期。

| 退出码 | 含义 |
|---|---|
| `0` | 备份创建成功，或事务到达 `committed`。 |
| `1` | 未产生事务结果的错误：输入无效、存储错误、权限不足、预览过期或不存在等。 |
| `2` | 事务未提交，例如 `rolledBack` 或 `inconsistent`；请查看输出的 `status`。 |
| `64` | 缺少必需参数，用法会打印到 stderr。 |

环境变量：`MACHINEID_DATA_DIR` 可覆盖数据目录，用于自动化和故障恢复。普通安装读写 `%LOCALAPPDATA%\MachineID-Manage\data`，所以请在拥有这些备份的同一个 Windows 用户下运行命令行。

## 6. 数据与配置

数据目录按以下顺序确定：

| 顺序 | 条件 | 结果 |
|---|---|---|
| 1 | `MACHINEID_DATA_DIR` 已设置且非空 | 使用指定目录。 |
| 2 | 可执行文件旁存在 `portable.mode` | `<可执行文件目录>\.data` |
| 3 | 其余情况 | `%LOCALAPPDATA%\MachineID-Manage\data`（必要时回退到 `%APPDATA%`）。 |

| 数据目录中的文件 | 内容 |
|---|---|
| `backups.json` | 已签名的备份记录：原始注册表字节、值类型、注册表视图、SHA-256、HMAC-SHA256、操作编号、原因、时间戳和备注。 |
| `operation.json` | 写前事务日志，包含原值、目标值、阶段、备份 ID 与时间戳。 |
| `recovery-report.json` | 启动恢复处理未完成日志时写出的最近一次报告：判定、原值/目标值/实际值与备份 ID。 |
| `operation.lock` | 让写操作跨进程串行执行的文件锁。 |
| `integrity.key` | 随机的 256 位 HMAC 密钥，只以 Windows DPAPI 保护的密文保存（`CRYPTPROTECT_LOCAL_MACHINE`，绑定本机）。 |

`backups.json` 和便携版 `.data` 目录含有真实机器标识，不要提交、贴进 issue 或原样分享便携目录。需要把备份迁移到另一套安装时，请用界面里的导出/导入传输包：导出带校验和，导入先校验再用接收方的本机密钥重新签名。`integrity.key` 必须和数据目录一起保留；它丢失或损坏时，已有本地记录会无法验证，程序不会静默换一个新密钥。

**从 v2.2 升级。** 普通安装的数据目录改到 `%LOCALAPPDATA%`。启动时程序还会检查可执行文件旁的旧 `.data\backups.json`，尽力导入 GUID 合法的记录，已导入的 ID 会跳过。这些旧记录按保存的 GUID 字符串重建（不是原始注册表字节），随后用本机密钥签名；旧文件保留不动，旧文件损坏也不会阻止启动。依赖这些备份前请先检查迁移后的卡片状态。

## 7. 安全模型与边界

**完整性。** 普通 SHA-256 用来发现意外损坏；每条新记录还带有本机随机密钥计算的 HMAC-SHA256，因此只改备份并重算 SHA-256 仍会被发现。该密钥只以绑定本机的 DPAPI 保护密文存在（`CRYPTPROTECT_LOCAL_MACHINE`）。外部导入的传输包先做结构与 SHA-256 校验，校验通过后还要用本机密钥重新签名，才能用于恢复。

**最小权限。** 界面不会把自己重启为管理员，而是生成一条包含操作类型、规范注册表位置和已签名备份的签名请求。`--elevated-helper` 在五分钟内接受它，复核后只执行一次写入或恢复并退出。取消 UAC 不会改动任何内容。

**无损还原的范围。** 工具能恢复它备份过的 `MachineGuid` 的精确原始字节、值类型和 64 位注册表视图。它**不**负责恢复或管理：

| 范围之外 | 原因 |
|---|---|
| Windows 激活 | 激活状态不保存在 `MachineGuid` 里。 |
| 第三方许可或服务端设备绑定 | 由各厂商管理，通常绑定账号或服务端记录。 |
| 应用缓存的设备指纹 | 每个应用自己有文件、数据库字段或按硬件计算的标识。 |
| 企业策略、域加入、MDM、BitLocker 状态 | 由各自的管理机制和优先级规则决定。 |
| 硬件 ID（SMBIOS UUID、磁盘序列号、网卡 MAC、TPM） | 属于固件或硬件值，不是这里管理的注册表字符串。 |

修改 `MachineGuid` 不是微软推荐的日常操作，可能影响软件许可或绑定设备的数据。修改前请保留独立的注册表导出或系统备份，并先核对机器上运行的软件。

**测试边界。** 默认 `cargo test` 使用内存注册表，自动化测试从不写真实注册表。管理员与普通权限助手的路径在开发期的一台 Windows 11 x64 机器上手动走通，之后把原值恢复并做了比对；其他 Windows 版本、域环境或第三方软件没有验证。发布的可执行文件未签名。

## 8. 本地开发与测试

| 命令 | 检查或构建什么 |
|---|---|
| `npm ci` | 按锁文件安装前端依赖。 |
| `npm run build` | Vite 生产构建到 `dist/`。 |
| `npm run tauri:dev` | 启动开发模式的桌面窗口。 |
| `npm run tauri:build` | 用仓库锁定的 Tauri CLI 构建发布版 exe、MSI 和 NSIS 安装包。 |
| `npm run lint` | ESLint flat config。 |
| `npm run typecheck` | `vue-tsc --noEmit`。 |
| `npm run test` | Vitest 单元与契约测试。 |
| `npm run test:coverage` | 用同样的测试生成 V8 覆盖率，并强制 `vitest.config.ts` 中配置的行、函数、分支、语句 80% 阈值；CI 使用此命令。 |
| `npm run test:e2e` | 针对已构建 `dist/` 的 Playwright 浏览器冒烟测试；首次先执行 `npx playwright install chromium`。这些测试在 Tauri IPC 边界做 mock，不写真实注册表。 |
| `npm run release:check` | 校验仓库内各处版本号一致。 |
| `cargo fmt --all -- --check` | Rust 格式检查。 |
| `cargo clippy --all-targets --all-features -- -D warnings` | Rust lint，警告视为错误。 |
| `cargo test` | 使用内存注册表替身的 Rust 单元与故障注入测试。 |
| `cargo audit` / `npm audit --audit-level=high` | 依赖安全审计。 |

GitHub Actions 工作流 [release.yml](./.github/workflows/release.yml) 在 PR 和推送时运行 `quality-check`、`security-audit`、`test`，三者都通过才允许发布。仓库结构：

```text
src-tauri/src/
  machine_id.rs    事务编排、预览、备份操作
  registry.rs      RegistryBackend 抽象与测试假注册表
  storage.rs       原子写文件、日志、导出导入、旧版导入
  integrity.rs     SHA-256、HMAC-SHA256、DPAPI 保护的密钥
  helper.rs        签名单次操作的提权助手
  model.rs         原始注册表值、状态、错误类型
  main.rs          Tauri 命令与命令行入口
src/               Vue 3 + TypeScript + Pinia 界面
scripts/           release-meta.mjs 与 create-portable.ps1
assets/readme/     README 首图与事务流程图
tests/, e2e/       Vitest 与 Playwright 测试
```

## 9. 恢复、排查与卸载

**写入过程中程序中断。** 重新启动程序，启动检查会读取 `operation.json`，比较原值、目标值和实际注册表值：

| 实际值 | 判定 |
|---|---|
| 等于原值 | 写入尚未发生或已回滚，操作按未提交关闭。 |
| 等于目标值 | 日志来不及补记但写入已成功，补记为已提交。 |
| 两者都不是或无法读取 | 状态为 `inconsistent`：写入保持锁定，界面显示原值、目标值、实际值与备份 ID。不要盲目覆盖，先和独立的系统备份核对，再使用显示的备份 ID。 |

窗口无法使用时，如要做普通恢复，可在同一 Windows 用户下运行 `machineid-manage.exe --restore <备份记录 ID>`。它走同一套校验与事务核心；未解决的 `inconsistent` 状态只会被报告，不会被绕过。

**UAC 被取消或失败。** 没有助手就不会开始写注册表；重新操作并在需要时同意 UAC 即可。

**备份卡片显示无效或不可恢复。** 说明 HMAC/SHA 校验失败或原始值格式异常。不要手改 `backups.json`；保留该记录或导出其他有效记录，必要时依靠独立的注册表备份。`integrity.key` 丢失或损坏会让已有本地记录无法验证，不要靠删除它来修复。

**换账号或换电脑。** 用界面导出/导入，不要直接复制 `.data` 或整个数据目录。普通安装位于原用户的 `%LOCALAPPDATA%`；密钥密文使用绑定本机的 DPAPI 保护（`CRYPTPROTECT_LOCAL_MACHINE`），换一台电脑无法解密。跨机迁移请走导出/导入。

**卸载。** 在 Windows 设置或安装程序条目中卸载。卸载不会修改 `MachineGuid`。`%LOCALAPPDATA%\MachineID-Manage\data` 会故意保留；先把需要的备份导出，不需要保留时再手动删除。便携版直接删除解压出的文件夹；确认迁移无误后，可执行文件旁遗留的旧 `.data` 也可以手动删除。

## 10. 发布流程

发行版由 GitHub Actions 按仓库里提交的版本号生成，不使用手动 `workflow_dispatch` 触发。

1. 同时更新 `package.json`、`package-lock.json`、`Cargo.toml`、`Cargo.lock` 与 `src-tauri/tauri.conf.json` 的版本号，再运行 `npm run release:check`。
2. 在两个更新日志 `CHANGELOG.md` 与 `CHANGELOG.zh.md` 中把条目放到 `## [x.y.z] - YYYY-MM-DD` 下；工作流会从这两个章节生成 Release 说明，可先用 `node scripts/release-meta.mjs notes x.y.z` 检查。
3. 推送到 `master` 或 `main`。三道门禁通过后，`release-windows` 运行 `npm run tauri:build`、打便携 ZIP 并生成 `SHA256SUMS.txt`；`create-release` 读取版本号，在该提交创建标签 `v<x.y.z>`，并用双语更新日志发布正式 Release。
4. 推送标签 `v<x.y.z>` 时必须与仓库版本一致。若 master 推送没有升版本号、而标签 `v<x.y.z>` 已指向旧提交，发布步骤会给出提示并跳过，不会覆盖旧资产。同一提交重跑工作流会幂等刷新资产。

## 11. License

[MIT](./LICENSE) © 2026 MachineID-Manage Contributors。中文许可证文本：[LICENSE.zh-CN](./LICENSE.zh-CN)。

更多文档：[贡献指南](./CONTRIBUTING.md) · [安全政策](./SECURITY.md) · [免责声明](./DISCLAIMER.md) · [English README](./README.md)
