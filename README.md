<p align="center">
  <img src="./assets/readme/banner.png" width="100%" alt="MachineID-Manage — Windows machine code manager">
</p>

<div align="center">

[![Release](https://img.shields.io/github/v/release/luxiaosen1995/MachineID-Manage?style=flat-square)](https://github.com/luxiaosen1995/MachineID-Manage/releases/latest)
[![CI](https://img.shields.io/github/actions/workflow/status/luxiaosen1995/MachineID-Manage/release.yml?branch=master&label=CI&style=flat-square)](https://github.com/luxiaosen1995/MachineID-Manage/actions/workflows/release.yml)
[![License: MIT](https://img.shields.io/badge/License-MIT-green?style=flat-square)](./LICENSE)
[![Windows x64](https://img.shields.io/badge/Windows%20x64-10%2F11-0078D6?style=flat-square)]()
[![Rust + Tauri 2 + Vue 3](https://img.shields.io/badge/Rust%20%2B%20Tauri%202%20%2B%20Vue%203-2C3E50?style=flat-square)]()

**English** | [简体中文](README.zh-CN.md)

</div>

---

## 1. What It Is

MachineID-Manage is a Windows machine code manager. It lets you save the current machine code, generate a new one, switch to a saved machine code, or restore the original, without editing the registry by hand. The value it manages is Windows `MachineGuid` (`HKLM\SOFTWARE\Microsoft\Cryptography\MachineGuid`), and the app is built with Rust, Tauri 2 and Vue 3.

- **Save.** Click Backup to keep the current machine code with an optional note. You can keep several snapshots and export them for safekeeping.
- **Generate or enter.** Generate a random UUID v4 machine code, or enter a specific GUID when you need one.
- **Switch or restore.** Pick any saved snapshot to switch back to that machine code, or restore the original value you started with.
- **Automatic protection.** Before every change, the app saves and verifies a fresh copy of the current value. After writing, it reads the value back; if the write or readback fails, it rolls back to the original bytes. If the state cannot be confirmed, it stops and tells you.
- **A normal desktop app.** Viewing, copying and backups run at normal user privilege. Each actual change asks for a single UAC confirmation.
- **One job, done carefully.** It manages only the machine code value. It does not handle Windows activation, third-party licenses, cached app device fingerprints or enterprise policies; keep your own system backup before changing it.

> Development note: this project was developed with AI assistance and is provided as-is, without warranties. Real registry writes were exercised on one Windows 11 x64 test machine; keep an independent system backup before changing `MachineGuid`. See [DISCLAIMER.md](./DISCLAIMER.md).

## 2. What It Does

| Capability | Behaviour |
|---|---|
| Read the current ID | Reads `MachineGuid` as the standard `REG_SZ` value from the 64-bit registry view and shows it in the UI. |
| Copy | Copies the displayed machine ID to the clipboard. |
| Manual backup | Creates a new verified snapshot on every click, with an optional note. A previously saved GUID does not suppress a new pre-write image. |
| Backup list | Shows whether each record is intact, restorable and equal to the current value; supports notes, deletion, export and import. |
| Random generation | Rust `OsRng` produces a UUID v4 (version and variant bits set). The preview is stored by the backend, expires after five minutes and can be consumed once. |
| Custom replacement | Accepts a standard hyphenated GUID, rejects the all-zero and all-F placeholders and a target equal to the current value, then runs the full transaction. |
| Restore | Verifies the selected record first, takes a fresh snapshot of the current value, then restores the original value type and bytes through the same transaction. |
| Integrity tools | Backups can be exported as a checksummed bundle and imported on another installation; imported records are re-signed with the local key after validation. |
| Recovery | A startup check reconciles an interrupted journal with the actual registry value and locks further writes when the state cannot be determined. |

## 3. How a Write Works

![MachineGuid transaction flow](./assets/readme/flow.png)

1. **Fresh snapshot.** The backend reads the current registry value and stores its raw data, value type and registry view in the data directory. The record gets a SHA-256 digest and an HMAC-SHA256 signature; it must be written, re-read and verified before anything touches `HKLM`.
2. **Signed elevation.** A normal-privilege process starts `--elevated-helper` for a single operation. The request is signed and valid for five minutes. The helper rechecks the request HMAC, trusted data directory, original value and signed backup, performs the operation once, then exits.
3. **Write attempt.** Under the operation lock the backend rechecks that the current value still equals the captured original, then writes the target using the original value type. A mismatch means another program changed the value, so the write is aborted.
4. **Readback.** The value is read again and compared with the target. A mismatch or write failure triggers compensating rollback to the exact original bytes, followed by another readback.
5. **Journal and outcome.** `operation.json` tracks `prepared`, `write_attempted`, `committed` and the rollback states. Only a confirmed readback is reported as success.

| Status | Meaning |
|---|---|
| `committed` | Readback confirmed the target. A later history write failure is reported as a warning and never turns a confirmed registry write into a failure. |
| `rolledBack` | The write or its readback failed, and the original raw value was restored and confirmed. The registry is unchanged. |
| `inconsistent` | The tool cannot prove the value is either the original or the target. Writes are locked and the UI shows original, target, current value and backup ID instead of guessing. |
| `interrupted` | The elevated helper response came back without a usable transaction status. It is treated as unresolved, and the next startup check reconciles the journal with the actual registry value. |

## 4. Quick Start

### 4.1 Requirements

| Item | Requirement |
|---|---|
| OS | Windows 10 or 11, x64. Real registry verification to date was performed on Windows 11 x64. |
| Runtime | WebView2 runtime; the installer uses the bootstrapper if it is missing. |
| Privileges | No administrator launch is needed for the UI, reads or backups. Each write asks for UAC confirmation through the helper. |
| Shipping | Release builds come from GitHub Actions. Installers are not code-signed, so SmartScreen may warn; verify the SHA-256 checksums or build from source. |

### 4.2 Install or run portable

Download from [Releases](https://github.com/luxiaosen1995/MachineID-Manage/releases/latest). Current v3.0.0 assets:

| File | Purpose |
|---|---|
| `MachineID-Manage_3.0.0_x64-setup.exe` | NSIS installer. |
| `MachineID-Manage_3.0.0_x64_en-US.msi` | MSI installer. |
| `MachineID-Manage_3.0.0_windows_portable.zip` | Portable folder containing the executable, `portable.mode` and an empty `.data/` directory. |
| `SHA256SUMS.txt` | SHA-256 for the three files above. |

1. For an installer, run it and start MachineID-Manage from the Start menu.
2. For the portable build, extract the ZIP to a writable folder and run `machineid-manage.exe` inside `MachineID-Manage_3.0.0_windows_portable/`. The `portable.mode` marker makes the app keep data in the adjacent `.data/` folder.
3. Optionally verify a download in PowerShell before running it:

   ```powershell
   Get-FileHash .\MachineID-Manage_3.0.0_x64-setup.exe -Algorithm SHA256
   Get-Content .\SHA256SUMS.txt
   ```

### 4.3 First use

1. Launch the app and check the current `MachineGuid` shown at the top.
2. Click **Backup** to create a verified snapshot, optionally with a description. Exporting a copy is recommended before a first change.
3. Use **Random generate** or **Custom replace**. Review old value, new value and backup location in the confirmation, then accept the UAC prompt for the single helper operation.
4. Restore from a backup card when needed. The restore is itself a transaction and first saves the current value.
5. The interface text and backup notes are in Chinese; the CLI prints stable English field names.

### 4.4 Build from source

| Requirement | Version / note |
|---|---|
| Node.js | `>=22.12.0`, from `package.json` `engines.node` |
| Rust | stable toolchain with the MSVC target and `rustfmt` / `clippy` |
| Tauri prerequisites | MSVC build tools, Windows SDK and WebView2 as required by Tauri 2 |

```powershell
git clone https://github.com/luxiaosen1995/MachineID-Manage.git
cd MachineID-Manage
npm ci
npm run tauri:dev      # development window
npm run tauri:build    # release executable, MSI and NSIS installers
```

Local build output: `target/release/machineid-manage.exe`, `target/release/bundle/msi/` and `target/release/bundle/nsis/`. Run `pwsh -File scripts/create-portable.ps1` after a release build to assemble the portable ZIP locally.

## 5. Command Line

The same executable exposes the transaction core without opening the window:

| Command | Touches registry | Behaviour |
|---|---|---|
| `machineid-manage.exe --backup [description]` | No | Creates a verified manual backup and prints `backupId`, `guid`, `sha256`. |
| `--generate [description]` | Yes, via UAC | Requests a backend preview and commits that exact UUID v4 through a transaction. |
| `--replace <GUID> [description]` | Yes, via UAC | Validates the GUID and performs a transactional replacement. |
| `--restore <backup-record-id>` | Yes, via UAC | Verifies the record, snapshots the current value and restores the backed-up value. |
| `--help`, `-h` | No | Prints usage. |
| `--elevated-helper <request-file>` | Yes, elevated | Internal UAC helper entry point; do not invoke it by hand. |

Transaction commands print `status: <TransactionStatus>`, `previousGuid`, `newGuid`, `message` and any `warning` lines. The preview generated by `--generate` is single-use and expires in five minutes.

| Exit code | Meaning |
|---|---|
| `0` | Backup created, or the transaction reached `committed`. |
| `1` | Operation rejected before or outside an outcome: invalid input, storage error, permission failure, expired or missing preview, usage handled by the CLI as a hard error. |
| `2` | A transaction returned without commit, for example `rolledBack` or `inconsistent`. Read the printed status. |
| `64` | Missing required argument; usage is printed to stderr. |

Environment: `MACHINEID_DATA_DIR` overrides the data directory for automation and recovery. Normal installs use `%LOCALAPPDATA%\MachineID-Manage\data`, so run the CLI as the same Windows user that owns those backups.

## 6. Data and Configuration

Data directory resolution order:

| Order | Condition | Result |
|---|---|---|
| 1 | `MACHINEID_DATA_DIR` is set and non-empty | The given directory. |
| 2 | `portable.mode` sits beside the executable | `<executable folder>\.data` |
| 3 | Otherwise | `%LOCALAPPDATA%\MachineID-Manage\data` (falls back to `%APPDATA%` if needed). |

| File in the data directory | Contents |
|---|---|
| `backups.json` | Signed backup records: raw registry bytes, value type, registry view, SHA-256, HMAC-SHA256, operation ID, reason, timestamp and notes. |
| `operation.json` | Write-ahead transaction journal with original/target values, stage, backup ID and timestamps. |
| `recovery-report.json` | Latest startup recovery finding for an unfinished journal: verdict, reason, original/target/current value and backup ID. |
| `operation.lock` | File lock that serialises write operations across processes. |
| `integrity.key` | Random 256-bit HMAC key, stored only as a machine-scoped Windows DPAPI-protected ciphertext (`CRYPTPROTECT_LOCAL_MACHINE`). |

`backups.json` and the portable `.data` folder contain real machine identifiers. Never commit them, paste them into an issue or share a portable folder as-is. To move backups between installations use the in-app export/import bundle: exports carry checksums, imports are validated and re-signed with the receiving installation key. Keep `integrity.key` with the data directory; losing or corrupting it leaves existing local records unverifiable instead of silently creating a new trust root.

**Upgrading from v2.2.** Normal installs now use `%LOCALAPPDATA%`. On startup the app also looks for a legacy `.data\backups.json` beside the executable and makes a best-effort import of records with valid GUIDs; already imported IDs are skipped. Such legacy records are rebuilt from their stored GUID string, not from original registry bytes, then signed locally. The legacy file is left in place, and a damaged legacy file does not block startup. Review migrated cards before relying on them.

## 7. Security and Boundaries

**Integrity.** Plain SHA-256 reveals accidental corruption. Each new record also carries HMAC-SHA256 under a per-installation random key, so editing a backup and recomputing its SHA-256 is still detected. The key lives only as a machine-scoped DPAPI-protected blob (`CRYPTPROTECT_LOCAL_MACHINE`). Imported transport bundles are first checked structurally and against their SHA-256, then re-signed with the local key before they can be used for restore.

**Least privilege.** The UI does not restart itself as administrator. A write builds a signed request containing the operation, canonical registry location and signed backup; `--elevated-helper` accepts it for five minutes, revalidates it, performs one write or restore and exits. Cancelling UAC changes nothing.

**What lossless restore covers.** The tool restores the exact raw bytes, value type and 64-bit registry view of the `MachineGuid` value it backed up. It does **not** restore or manage:

| Outside scope | Why |
|---|---|
| Windows activation | Not stored in `MachineGuid`. |
| Third-party licenses or server-side device bindings | Owned by each vendor and often tied to an account or server record. |
| Cached application fingerprints | Each app defines its own files, database fields or hardware-derived hash. |
| Enterprise policy, domain join, MDM or BitLocker state | Controlled by their own management plane and priority rules. |
| Hardware IDs (SMBIOS UUID, disk serial, MAC, TPM) | Firmware or hardware values, not registry strings managed here. |

Changing `MachineGuid` is not a routine Microsoft-supported operation. It may affect software licensing or device-bound data. Keep an independent registry export or system backup first, and review the software on the machine before changing the value.

**Test boundary.** Default `cargo test` runs against an in-memory registry; real registry writes are never part of the automated test suite. The admin and non-admin helper paths were exercised manually on one Windows 11 x64 machine, with the original value restored and compared afterwards. Other Windows builds, domain environments and third-party applications were not verified. Release binaries are unsigned.

## 8. Build and Test

| Command | What it checks or builds |
|---|---|
| `npm ci` | Installs the locked frontend dependencies. |
| `npm run build` | Vite production build to `dist/`. |
| `npm run tauri:dev` | Runs the desktop app in development. |
| `npm run tauri:build` | Builds the release exe plus MSI and NSIS installers through the repo-pinned Tauri CLI. |
| `npm run lint` | ESLint flat config. |
| `npm run typecheck` | `vue-tsc --noEmit`. |
| `npm run test` | Vitest unit and contract tests. |
| `npm run test:coverage` | Runs the same tests with V8 coverage and enforces the 80% thresholds for lines, functions, branches and statements configured in `vitest.config.ts`; CI uses this command. |
| `npm run test:e2e` | Playwright browser smoke tests against the built `dist/`; first run `npx playwright install chromium`. These mock the Tauri IPC boundary and do not write the real registry. |
| `npm run release:check` | Verifies that every version source in the repository matches. |
| `cargo fmt --all -- --check` | Rust formatting. |
| `cargo clippy --all-targets --all-features -- -D warnings` | Rust lints, warnings denied. |
| `cargo test` | Rust unit and failure-injection tests using the in-memory registry fake. |
| `cargo audit` / `npm audit --audit-level=high` | Dependency audit gates. |

The GitHub Actions workflow [release.yml](./.github/workflows/release.yml) runs `quality-check`, `security-audit` and `test` for pull requests and pushes. All three block release. Repository layout:

```text
src-tauri/src/
  machine_id.rs    transaction orchestration, previews, backup operations
  registry.rs      RegistryBackend abstraction and fake registry for tests
  storage.rs       atomic files, journals, export/import, legacy import
  integrity.rs     SHA-256, HMAC-SHA256, DPAPI-protected key
  helper.rs        signed single-operation elevated helper
  model.rs         raw registry value, statuses, error types
  main.rs          Tauri commands and CLI entry points
src/               Vue 3 + TypeScript + Pinia UI
scripts/           release-meta.mjs and create-portable.ps1
assets/readme/     README banner and transaction flow image
tests/, e2e/       Vitest and Playwright suites
```

## 9. Recovery, Troubleshooting and Uninstall

**The app stopped during a write.** Start it again. The startup check reads `operation.json` and compares the original, target and actual registry values:

| Actual value | Interpretation |
|---|---|
| Equals the original | The write did not happen or was already rolled back; the operation is closed as not committed. |
| Equals the target | The write succeeded before the journal caught up; it is recorded as committed. |
| Neither value, or unreadable | State is reported as `inconsistent`; writes stay locked, and the UI shows original, target, current value and backup ID. Do not overwrite blindly: compare with your independent backup and use the reported backup ID. |

For an ordinary restore when the window cannot be used, run `machineid-manage.exe --restore <backup-record-id>` as the same user. It goes through the same verification and transaction core; an unresolved inconsistent state is reported rather than bypassed.

**UAC was cancelled or failed.** No registry write starts without the helper. Launch again and approve the prompt when ready.

**A backup card is flagged invalid or not restorable.** The HMAC/SHA check failed or the raw value is malformed. Do not hand-edit `backups.json`; keep the card or export other valid records, and rely on an independent registry backup if needed. Missing or corrupt `integrity.key` makes existing local records unverifiable; do not delete it in the hope of fixing them.

**Moving to another account or PC.** Use export/import rather than copying `.data` or the installed data directory. A normal install sits in the original user's `%LOCALAPPDATA%`; the key blob uses machine-scoped DPAPI, so it cannot be decrypted on another PC. Export/import is the supported transfer path.

**Uninstall.** Remove the app through Windows Settings or the installer entry. Uninstalling never changes `MachineGuid`. The data directory `%LOCALAPPDATA%\MachineID-Manage\data` is intentionally left behind; export anything needed, then delete it if backups should not remain. For the portable build delete the extracted folder. A legacy `.data` folder left beside the executable can also be deleted after verifying the imported records.

## 10. Releasing

Releases are produced by GitHub Actions from the version committed in the repository. No manual `workflow_dispatch` trigger is used.

1. Update the version in `package.json`, `package-lock.json`, `Cargo.toml`, `Cargo.lock` and `src-tauri/tauri.conf.json`, then run `npm run release:check`.
2. Move the entries in both `CHANGELOG.md` and `CHANGELOG.zh.md` under `## [x.y.z] - YYYY-MM-DD`; the workflow builds release notes from these sections. Test with `node scripts/release-meta.mjs notes x.y.z`.
3. Push to `master` or `main`. After the three gates pass, `release-windows` runs `npm run tauri:build`, packages the portable ZIP and writes `SHA256SUMS.txt`; `create-release` reads the version, creates tag `v<x.y.z>` at that commit and publishes the Release with the bilingual changelog section.
4. Pushing tag `v<x.y.z>` must match the repository version. If a master push does not bump the version and tag `v<x.y.z>` already points to an older commit, the deployment job skips publishing with a notice instead of overwriting old assets. Re-running the workflow for the same commit refreshes assets idempotently.

## 11. License

[MIT](./LICENSE) © 2026 MachineID-Manage Contributors. Chinese license text: [LICENSE.zh-CN](./LICENSE.zh-CN).

More docs: [Contributing](./CONTRIBUTING.md) · [Security policy](./SECURITY.md) · [Disclaimer](./DISCLAIMER.md) · [中文 README](./README.zh-CN.md)
