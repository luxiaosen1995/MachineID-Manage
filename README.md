<p align="center">
  <img src="./assets/readme/banner.png" width="100%" alt="MachineID-Manage —— Windows MachineGuid 快照备份与回滚管理器">
</p>

<div align="center">

[![Release](https://img.shields.io/github/v/release/luxiaosen1995/MachineID-Manage?style=flat-square)](https://github.com/luxiaosen1995/MachineID-Manage/releases)
[![CI](https://img.shields.io/github/actions/workflow/status/luxiaosen1995/MachineID-Manage/release.yml?branch=master&label=CI&style=flat-square)](./.github/workflows/release.yml)
[![Windows x64](https://img.shields.io/badge/Windows%20x64-10%2F11-0078D6?style=flat-square)]()
[![License](https://img.shields.io/badge/License-MIT-green?style=flat-square&logo=opensourceinitiative&logoColor=white)](./LICENSE)

</div>

---

## 1. 它是什么

MachineID-Manage 是一个运行在 Windows 10 / 11 x64 上的 `MachineGuid` 事务管理工具（当前版本 `3.0.1`，Tauri 2 + Vue 3 + Rust）。主界面保持普通权限运行，写入注册表时只为单次操作弹一次系统 UAC，由独立的短生命周期助手完成写入并退出。

它的职责边界很清楚：只读取、备份、替换和恢复 `HKLM\SOFTWARE\Microsoft\Cryptography` 下的 `MachineGuid`（64 位注册表视图，`REG_SZ`）。**不负责**恢复 Windows 激活状态、第三方软件许可证、应用缓存的设备指纹或服务端绑定关系。

- **写前必拍快照**：每次真正写入前先抓取当前原始字节落盘、做 SHA-256 与本地 HMAC-SHA256 校验；即使同一个 GUID 以前备份过也不跳过这一步。
- **读回与回滚闭环**：写入后立刻读回核对；读回不符会自动回滚到原始字节并确认，分别返回 `committed`、`rolledBack` 或 `inconsistent`。
- **列表找得回、点得准**：备份按 `operationId` 聚成「一次换机操作」卡片，提供带文字的「恢复」按钮和手动备份筛选；写后 `post` 快照收进卡片详情，磁盘审计记录不删。
- **界面与反馈收敛**：宽屏为左右双栏工作台、窄窗紧凑单栏；复制、刷新、取消 UAC 等轻量反馈走自动消失的 toast，不层层弹确认框。

## 2. 效果预览

![宽屏工作台界面（合成示例数据）](./docs/images/workbench.png)

上图使用合成 GUID 与测试快照展示界面结构（不代表任何真实机器数据）：左栏为当前值与三个主操作，右栏为按回滚点分组的「备份与恢复」列表。

## 3. 过程 / 工作原理

![一次安全替换的完整事务](./assets/readme/flow.png)

| 阶段 | 行为 | 失败时的结果 |
| --- | --- | --- |
| 1. 目标预检 | 校验 GUID 格式、排除全 0 / 全 F、按原始字节排除与当前值相同；恢复时先验证快照存在且签名有效；UAC 之前完成预检 | 直接返回对应业务错误码，不弹 UAC、不写盘 |
| 2. 写前快照与写前日志 | 读取当前原始 `RawRegistryValue`（值类型 + 原始字节），写入 `backups.json` 并二次读源确认未变；写 `operation.json`（`Prepared` → `WriteAttempted`） | 快照未成功落盘绝不碰注册表；源值被外部改动返回 `SourceChanged` 并在列表标「已中止未写入」 |
| 3. 窄权限助手执行 | 普通权限下生成带 HMAC 签名与 5 分钟有效期的请求文件，通过 `runas` 拉起 `--elevated-helper`；父进程监控子进程句柄，助手提前退出会立即报错 | 取消 UAC 返回 `elevationCancelled`；超时写取消标记，阻止迟到的 UAC 点击执行孤儿请求 |
| 4. 写入、读回与收尾 | 沿用 `REG_SZ` 写目标原始字节并立即读回；相等后记 `Committed` 并补写后历史记录；不相等则回滚原值并二次确认 | 回滚确认成功返回 `rolledBack`（退出码 2）；回滚也失败返回 `inconsistent` 并锁定普通写入 |

事务终态与恢复语义：

| 状态 | 含义 | 界面的下一步 |
| --- | --- | --- |
| `committed` | 读回确认新值已生效 | toast 提示并刷新当前值与备份分组 |
| `rolledBack` | 写入未生效或已恢复确认的原值 | 警告提示，当前值卡继续显示原值 |
| `inconsistent` | 当前注册表值既不是原值也不是目标值 | 顶部常驻「恢复告警卡」展示原值/目标值/当前值与备份 ID，点「恢复到写前快照」经一次人工确认后执行显式授权恢复；关闭弹窗不会销毁现场信息 |

## 4. 快速开始

### 4.1 前置条件

| 项目 | 要求 |
| --- | --- |
| 操作系统 | Windows 10 / 11 x64 |
| 运行权限 | 查看、复制、手动备份无需管理员；修改/恢复注册表需批准一次 UAC |
| 本机 WebView | 使用系统自带 WebView2；安装包默认用下载引导器补齐（`downloadBootstrapper`） |
| 源码构建工具 | Node.js `>=22.12.0`、Rust stable（含 rustfmt、clippy，建议 MSVC 工具链） |

### 4.2 安装或运行便携版

1. 从仓库 Releases 页面下载 `.msi`、`.exe`（NSIS）安装包，或下载 `MachineID-Manage_<版本>_windows_portable.zip`。
2. 当前发布的安装包**未做代码签名（Authenticode 未签名）**，Windows SmartScreen 出现提示是已知情况；下载后可对照 Release 中的 `SHA256SUMS.txt` 核对哈希。
3. 安装版直接启动 `MachineID-Manage.exe`；便携版需保证同目录存在空的 `portable.mode` 标记文件，解压包内已附带，此时数据写入可执行文件旁的 `.data` 目录。

### 4.3 首次使用与验证

- 打开软件后默认窗口为 `900×700`（最小 `700×500`），首屏即可看到当前 MachineGuid 与至少两条回滚点记录及其「恢复」按钮。
- 想验证备份闭环：点「备份机器码」→ 右下角 toast 提示创建成功 → 在「手动备份」筛选中能看到新记录。
- 从源码运行：克隆仓库后在仓库根目录执行下面命令。

```bash
npm ci
npm run tauri:dev
```

## 5. 命令行

同一个可执行文件带有非窗口命令行入口，与图形界面共用同一套 Rust 事务核心。

| 命令 | 是否改注册表 | 说明 |
| --- | --- | --- |
| `MachineID-Manage.exe --help`（或 `-h`） | 否 | 用法文本输出到 stdout，退出码 `0` |
| `MachineID-Manage.exe --backup [描述]` | 否（只读 HKLM） | 创建一条经过校验的手动备份，输出 `backupId`、`guid`、`sha256` |
| `MachineID-Manage.exe --generate [描述]` | 是（按需经 UAC） | 后端生成一次性 UUID v4 预览并提交事务 |
| `MachineID-Manage.exe --replace <GUID> [描述]` | 是（按需经 UAC） | 替换为指定 36 位 GUID（拒绝全 0 / 全 F 与当前原始字节同值） |
| `MachineID-Manage.exe --restore <记录 ID>` | 是（按需经 UAC） | 普通恢复：为当前值拍快照后恢复备份原始字节；存在未解决 `inconsistent` 时不绕过锁 |
| `MachineID-Manage.exe --restore <记录 ID> --force-inconsistent` | 是（按需经 UAC） | 显式授权恢复：仅在未解决 `inconsistent` 下人工确认使用指定快照覆盖，执行前把当前异常原始字节另存到 `rescue-snapshots/` |
| `MachineID-Manage.exe --elevated-helper <请求文件>` | 内部使用 | 提权助手入口，由主程序拉起，不要手动调用 |

退出码说明：

| 退出码 | 含义 |
| --- | --- |
| `0` | 手动备份创建成功，或事务读回确认为 `committed` |
| `1` | 未产生提交结果的错误（参数/权限取消/存储/预检失败等） |
| `2` | 产生了事务结果但未提交（`rolledBack` 或 `inconsistent`） |
| `64` | 缺少必需参数，用法输出到 stderr |

事务命令会向 stdout 输出 `status`、`previousGuid`、`newGuid`、`message` 以及可能的 `warning` 行。发布版可执行文件是 Windows GUI 子系统程序：在 Windows PowerShell 里交互执行时建议加管道或重定向（例如 `& .\MachineID-Manage.exe --backup | Out-String`），以便等待进程结束并捕获标准输出。CLI 读写数据目录同样遵循第 6 节的目录规则。

## 6. 配置与目录

| 配置项 | 默认值 | 说明 |
| --- | --- | --- |
| 标准安装数据目录 | `%LOCALAPPDATA%\MachineID-Manage\data` | 普通安装默认目录（找不到时回退 `APPDATA`） |
| 便携模式 | 可执行文件旁的 `.data` | 仅当同目录存在 `portable.mode` 文件时启用 |
| `MACHINEID_DATA_DIR` | 无（未设置时用上面规则） | 显式覆盖数据目录，供自动化与恢复排查使用 |
| 旧版迁移来源 | 可执行文件旁的 `.data\backups.json` | 存在时启动做一次尽力迁移，不删除原文件；损坏的旧文件不会阻塞启动 |

数据目录内主要文件：

| 文件 / 目录 | 作用 |
| --- | --- |
| `backups.json` | 只追加快照记录、每条记录备注（`notes`）、操作级说明（`operationNotes`）与中止标记；按 `(timestamp, id)` 最新在前返回 |
| `backups.json.bak` | 上一代备份库副本；主文件损坏或 schema 版本不符时自动回退读取 `.bak`（不覆盖主文件） |
| `integrity.key` | 32 字节随机密钥，经 Windows DPAPI `CRYPTPROTECT_LOCAL_MACHINE` 保护落盘；**不要手工删除或覆盖**，否则历史记录无法通过本机签名校验 |
| `operation.json` | 最近一次写入/恢复的操作日志（阶段、原值、目标值、写前快照 ID） |
| `recovery-report.json` | 启动恢复核对生成的报告；只有 journal 终结后才允许确认清除，未决 `inconsistent` 不允许只删报告掩盖现场 |
| `rescue-snapshots/` | 显式 `inconsistent` 人工恢复前，对当前非预期原始字节（即使不是标准 GUID）做的现场保护 JSON（含 `valueType`、`rawDataHex`、`sha256`） |
| `helper-requests/` | 提权请求/响应与取消标记文件 |

## 7. 安全机制与设计取舍

- **写前快照宁多勿漏**：每次写入前重新保存一份当前原始值快照是刻意的安全设计，不是 bug。为避免「重复感」误导操作，界面把 `postReplace` 等写后记录收进操作卡的「写后记录详情」里；磁盘记录与导出范围不变，也可切到「全部记录」看完整审计列表。
- **宽权限密钥保护范围是有意的取舍**：`integrity.key` 用 DPAPI `CRYPTPROTECT_LOCAL_MACHINE` 而非当前用户作用域加密——因为普通权限用户在 UAC 输入管理员凭据后，助手进程可能以另一个管理员账号运行，仍需读取同一数据目录的密钥。密钥文件本身受用户数据目录 ACL 保护，但本地 HMAC 防的是篡改、损坏与跨机器误导入，不能防御已在你账户下运行任意代码的恶意程序。
- **导入与导出**：导入外部备份包时先逐条验证格式、原始值与 SHA-256，全部通过后以本机密钥重新签名；同一 ID 对应不同内容报「导入记录冲突」（整批拒绝，不写一半），备注统一截断到 200 字。导出跳过校验失败的记录并在结果里明确告知跳过条数。
- **崩溃恢复不靠猜**：启动时按 `operation.json` 对比原值、目标值与当前注册表值；三者匹配规则明确才自动结案，当前值落在两者之外时宁可锁定普通写入也不自动覆盖，恢复出口交给明确的人工确认。
- **构建基线回到通用 x64**：仓库不再强制 `target-cpu=x86-64-v3`（AVX2），release profile 统一在根 `Cargo.toml` 生效（`lto = "thin"`、`opt-level = "z"`、`strip = true`），避免无 AVX2 的老机器非法指令崩溃并控制体积。

## 8. 本地开发与测试

常用 npm 脚本：

| 命令 | 作用 |
| --- | --- |
| `npm run tauri:dev` | 启动桌面开发模式 |
| `npm run tauri:build` | 构建前端并打包 MSI / NSIS 安装包 |
| `npm run lint` | ESLint 静态检查 |
| `npm run typecheck` | 同时用 `tsconfig.json` 与 `tsconfig.test.json` 检查 `src/`、`tests/`、`e2e/` 类型 |
| `npm run test:coverage` | Vitest 单元/组件/安全契约测试并检查覆盖率门槛（≥80%） |
| `npm run test:e2e` | Playwright 浏览器测试（mock IPC，不写真实注册表） |
| `npm run release:check` | 校验 package.json、Cargo.toml、tauri.conf.json 等 6 处版本号一致 |

提交前完整门禁：

```bash
cargo fmt --all -- --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test
npm run typecheck
npm run lint
npm run test:coverage
npm run test:e2e
npm run build
npm run release:check
```

测试安全约定：Rust 测试默认全部使用内存 `FakeRegistry` 与临时目录，绝不碰真实 `HKLM`、绝不触发真实 UAC。仓库结构与开发规范另见 [CONTRIBUTING.md](./CONTRIBUTING.md) 与界面规范 [DESIGN.md](./DESIGN.md)。

## 9. 恢复、排查与卸载

- **列表备份提示「加载失败」而不是「暂无备份」**：说明 `backups.json` 损坏或版本不符；程序会自动尝试读取 `.bak` 上一代副本（若成功读取会正常显示记录），否则请先不要覆盖写入，导出或备份数据目录后再处理。
- **顶部出现「状态不一致」常驻红卡**：按卡片上的原值/目标值/当前实际值核对现场；确认要以写前快照恢复时点击「恢复到写前快照」并批准一次确认/UAC。窗口无法打开时可在终端运行第 5 节的 `--restore <记录 ID> --force-inconsistent`。
- **卸载**：在 Windows「设置 → 应用」或开始菜单卸载项卸载。卸载只删除程序文件，不会改动 `MachineGuid`，也不会删除 `%LOCALAPPDATA%\MachineID-Manage\data`；确认不需要历史快照后可手动删除该目录。便携版先备份需要的导出包，再删除解压目录（内含 `.data` 与 `portable.mode`）。
- 其他安全细节见 [SECURITY.md](./SECURITY.md)，使用风险见 [DISCLAIMER.md](./DISCLAIMER.md)，版本变更记录见 [CHANGELOG.md](./CHANGELOG.md)。

## 10. 发布与常见问题

CI 配置在 [.github/workflows/release.yml](./.github/workflows/release.yml)：推送到 `master`/`main` 或 `v*` 标签后，依次跑质量（fmt、clippy、typecheck、lint、build、版本一致性）、安全（`cargo audit`、`npm audit`）与测试（覆盖率、E2E、Rust 测试）三道阻断门禁，全绿后在 Windows 构建 MSI、NSIS 安装包、便携 ZIP 与 `SHA256SUMS.txt`。只有 tag 尚不存在或指向当前提交时才创建/更新 Release；普通推 master 而未升版本号会跳过发布，不会覆盖旧版本资产。默认 `GITHUB_TOKEN` 权限收紧为只读，仅发布任务单独授予 `contents: write`。

**普通权限为什么也能点替换？**
界面进程保持普通权限是为了缩小攻击面；点确认后只为这一次注册表写入弹出一次 Windows UAC，由窄权限助手执行。

**列表里为什么看不到「替换后记录」那一行了，是不是没备份？**
没有丢。每次成功写入仍然同时保存写前快照和写后快照；界面默认把写后快照折叠在对应操作卡的「展开写后记录详情」里，也可以切到「全部记录」平铺查看。孤儿写后记录（缺少对应写前记录）会作为单条「替换后记录」正常显示，不会出现「自己变成自己」的假对比箭头。

**替换或恢复 `MachineGuid` 后软件授权能恢复吗？**
不保证。`MachineGuid` 只是部分软件识别设备的一个输入，本产品只恢复这一个注册表值，不会触碰激活缓存、TPM/硬件指纹或服务端授权记录。

## 11. License

[MIT](./LICENSE)（[中文参考](./LICENSE.zh-CN)）© 2026 MachineID-Manage Contributors