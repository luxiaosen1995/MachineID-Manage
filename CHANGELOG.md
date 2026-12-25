# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).


## [Unreleased]

### Added
- Explicit `inconsistent` recovery channel in both GUI (persistent recovery alert card with one-step authorized restore) and CLI (`--restore <id> --force-inconsistent`), writing a `rescue-snapshots/*.json` capture of non-standard current raw bytes before overwriting and refusing plain `acknowledge` while the journal is unresolved.
- Structured IPC error contract `CommandError` (`code`, `message`, `status?`, `currentGuid?`) across all async Tauri commands, business error-code passthrough from the elevated helper, and orphan `post` snapshot handling so post-only records never render as self-to-self rollback pairs.
- Grouped backup workbench (`回滚点` / `手动备份` / `全部记录` views, keyword search, expandable post-restore details), non-blocking toast feedback, accessible `radix-vue` dialog base (`BaseDialog`), `DESIGN.md` design spec and fixture-driven viewport/browser tests.

### Changed
- Transaction hardening: target/pending-recovery preflight runs before UAC elevation; random previews are consumed only on `committed` (retryable after UAC cancel or pre-write abort); `equalsCurrent` and `TargetSameAsCurrent` compare exact registry bytes rather than canonical uppercase strings; source-changed aborts mark the orphaned pre-snapshot as `aborted` instead of hiding it.
- Storage and helper reliability: `list_backups` sorts newest-first and eliminates per-row JSON reloads (O(N²) → single load); corrupted primary store falls back to `.bak` without overwriting it; global service init failure is no longer cached forever; elevated helper runs via `ShellExecuteExW` with child-process exit monitoring, timeout cancellation markers and early-failure response envelopes.
- UI & layout: wide dual-column workbench (>=1280px) and compact single-column flow with single-scroll backup list; visible text `恢复` buttons; simplified single-confirmation random/replace flows; narrowed Tauri CI token permissions to `contents: read` by default.
- Build configuration: moved `[profile.release]` to the workspace root (thin LTO, `opt-level="z"`, strip; dropped `panic = "abort"`), removed forced `target-cpu=x86-64-v3` and invalid Cargo config sections, removed unused dependencies (`vue-router`, `@vueuse/core`, `tailwindcss-animate`, `tray-icon`, `lazy_static`, `anyhow`, dead platform stubs and dead CSS).
## [3.0.1] - 2026-12-22

### Changed
- Quality gates: the CI test job now runs `npm run test:coverage` with blocking coverage thresholds; added contract tests for release workflow triggers and gates, and for documented commands and local links.
- Repository documentation: following a blinded comparison, replaced `AGENTS.md` with minimal inspect-and-verify instructions; corrected `CONTRIBUTING.md` to the current stack, commands and contribution flow; synced the coverage command and new release asset names in both READMEs.
- This release contains no application runtime feature, dependency-version or data-format changes. The Windows installers, MSI and portable ZIP were rebuilt to publish these changes.

## [3.0.0] - 2026-12-21

### Upgrade notes

- v3.0.0 repositions the product as a MachineGuid transaction manager. Keep an independent system backup before first use; restoring `MachineGuid` does not restore Windows activation, software licenses, cached application fingerprints, server-side device bindings, or enterprise policies.
- Normal installs now store data in `%LOCALAPPDATA%\MachineID-Manage\data`; portable builds use `.data` only when an explicit `portable.mode` marker exists beside the executable.
- On startup, valid records from a v2.2 `.data/backups.json` beside the executable are imported best-effort into the new store. Legacy records are rebuilt from their stored GUID strings rather than exact original registry bytes, signed with this installation's new HMAC key, and the legacy file is left in place.

### Added
- Transactional MachineGuid replacement/restoration with verified raw registry snapshots, SHA-256 checks, write-ahead operation journal, readback confirmation and compensating rollback.
- Crash recovery on startup with explicit `committed`, `rolledBack`, `inconsistent` and interrupted states.
- Backend-issued single-use randomized GUID previews, immutable backup notes, export/import, and `--restore <record-id>` command-line recovery.
- Local HMAC-SHA256 authentication for every new backup record, with a random 256-bit key stored only as a DPAPI-protected `integrity.key`.
- Least-privilege `--elevated-helper` mode: one signed five-minute request per confirmed write, validated against the original value and signed preimage before touching HKLM.
- CLI modes `--backup`, `--generate`, `--replace <guid>` in addition to `--restore`, using the same transaction core.
- Rust registry abstraction and failure-injection tests; Playwright browser smoke and blocking CI gates.
- Best-effort startup import of v2.2 `.data/backups.json` records found beside the executable; the legacy file is left untouched and a corrupt legacy file never blocks startup.

### Changed
- Normal data storage now defaults to `%LOCALAPPDATA%\\MachineID-Manage\\data`; portable mode requires an explicit `portable.mode` marker.
- Removed the unused second DDD architecture and stale BDD/placeholder tests; unified the Rust↔TypeScript camelCase contract with a shared serialization fixture.
- Switched to flat ESLint config, made quality/security/test jobs blocking, and removed the unused Tauri shell plugin and permission.
- The UI no longer restarts itself as administrator; normal-privilege UI requests a single UAC helper operation, while backend privileges remain the final authority.
- Upgraded vulnerable npm/Rust transitive dependencies so `npm audit --audit-level=high` and `cargo audit` pass.

### Security
- Removed the tracked machine GUID backup file from the current tree and rewrote the public history to purge the blob from reachable branches/tags; all tags were rewritten.

## [1.4.0] - 2026-01-28

### Added
- Platform-specific machine ID management modules for Windows, macOS, and Linux
- Permission checking and management system
- Admin restart functionality for elevated privileges
- Comprehensive compatibility documentation (COMPATIBILITY_FIXES.md, COMPATIBILITY_REPORT.md)
- AGENTS.md for AI agent development guidelines

### Changed
- **BREAKING**: Migrated from Tauri 1.x to Tauri 1.5 to resolve dependency compatibility issues
- Refactored GitHub Actions workflow using official Tauri Action
- Updated frontend UI with improved dialogs and styling
- Enhanced machine ID read/write operations with better error handling
- Optimized build configuration for cross-platform compatibility

### Fixed
- Fixed GitHub Actions workflow YAML syntax errors
- Resolved macOS build issues by disabling LTO optimization
- Fixed cookie dependency by downgrading to v0.17.0 and using git source
- Fixed Windows registry permission handling
- Added cargo clean step to GitHub Actions to resolve cache issues

### Technical Improvements
- Updated Cargo dependencies for better compatibility
- Improved Tauri configuration and capabilities
- Enhanced platform-specific code organization
- Better internationalization support (i18n)
- Optimized frontend code structure and performance

### Documentation
- Added comprehensive platform compatibility matrix
- Updated installation and usage instructions
- Added security notes and best practices
- Improved project structure documentation

## [1.3.7] - Previous Release

### Added
- Initial stable release
- Basic MachineGuid management features
- Backup and restore functionality
- Random GUID generation
- Custom MachineGuid replacement

---

[1.4.0]: https://github.com/luxiaosen1995/MachineID-Manage/releases/tag/v1.4.0
[1.3.7]: https://github.com/luxiaosen1995/MachineID-Manage/releases/tag/v1.3.7
[3.0.1]: https://github.com/luxiaosen1995/MachineID-Manage/releases/tag/v3.0.1
[3.0.0]: https://github.com/luxiaosen1995/MachineID-Manage/releases/tag/v3.0.0
