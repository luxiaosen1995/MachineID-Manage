# MachineID-Manage v3.0.1 全面代码审查与重构/优化方案

- 审查基线：提交 `05974ce`（`chore(release): 发布 v3.0.1`），分支 `master` 与 `origin/master` 同步。
- 审查性质：**只读审查 + 独立视觉/UX 双轨评审 + TDD 失败复现取证**。未修改任何 `src/` 或 `src-tauri/` 生产文件，未提交、未推送。临时注入 Rust 单元测试的复现运行全部使用 `FakeRegistry` + 系统临时目录，不接触真实 `HKLM`，测完已逐字节还原源码（`git diff --exit-code` 为 0）。
- 确定性标记：**【已验证】** 代码或本机实测直接证明；**【推断】** 由代码/机制推导但未在真机触发；**【未验证】** 本次未取证。

---

## 0. 核心结论：不需要推倒全量重构，但需要「事务核心保留 + 4 处局部结构重构 + 一批 P0 缺陷修复」

### 为什么不能全量重写
- 后端事务骨架已经是对的：可注入 `RegistryBackend` trait（`src-tauri/src/registry.rs:5-9`）、测试内存注册表隔离 `HKLM`（`:132-241`）、HMAC-SHA256 + DPAPI 密钥（`integrity.rs`）、原子写与 `.bak` 上一代保留（`storage.rs:97-162`）、写前快照校验→二次读源值防并发覆盖→写后读回→失败回滚→操作日志崩溃核对（`machine_id.rs:447-673`）、一次性预览 GUID 与窄权限签名助手（`helper.rs`）。这些安全不变量真实存在并有测试覆盖，重写风险远大于收益。
- 前端体量与分层可控：全部 Vue 组件 + store 约 2,900 行，最大组件 `BackupList.vue` 348 行；无遗留多层 DDD 目录，`package.json`、类型声明与状态流清晰。91 个 Vitest 测试与 38 个 Rust 测试全绿。

### 为什么不能只靠“修修补补”
有 4 个结构性接缝靠改几行 CSS 或小补丁解决不了，会反复带病：
1. **恢复状态机接缝（后端 journal ↔ 前端启动恢复卡片）**：`inconsistent` 下应用内恢复和 CLI `--restore` 都被同一把 `PendingRecovery` 锁拦截（实测复现），而界面明确指示用户去跑这条必然失败的 `--restore` 命令；点「确定」或误点遮罩还会删掉报告文件、下次启动又重新生成。必须重构「未决操作锁」与「人工授权恢复通道」的状态机，而不是改提示文案。
2. **IPC 执行与错误契约接缝（Rust command ↔ helper ↔ 前端 store）**：所有命令是非 `async` 同步函数，在 Tauri 主线程跑注册表、磁盘 fsync 和最长 120 秒的 UAC 轮询；`BackupError.kind()` 只写进 tracing 日志，跨 IPC 退化为 `Result<_, String>`，助手内部业务错误又被统一包成 `HelperProtocol`，前端拿不到 `code` / `status` / `currentGuid`，无法做分级交互。需要改为 async command + `spawn_blocking` + 可序列化 `CommandError` + 助手错误码透传。
3. **备份领域模型 ↔ 列表展示投影接缝**：磁盘上是只追加审计记录（每次写前 `pre` + 写后 `post` 各一条），列表直接把物理记录平铺、按插入升序排列，且把用户输入的操作备注挂在旧 GUID 的 `pre` 记录上。要解决“重复备份多”又不动写前快照安全底线，必须在读接口或前端 selector 层引入 `operationId` 分组视图模型（区分展示与磁盘审计），并消除 `item_for` 每行重读一次 JSON 的 O(N²) 存储访问。
4. **对话框与全局反馈基座**：4 个手写弹窗无 `role/aria-modal`、无焦点锁/Esc、多行文本换行被 CSS 折叠、无最大高度滚动、重入覆盖 resolver；成功/复制等微反馈也全是阻塞式模态框。建议基于项目**已经安装**的 `radix-vue` Dialog 组件（本地 `node_modules/radix-vue` 已核实）收敛为统一 `BaseDialog` + 非阻塞 toast。

### 整体路线建议
- **路线**：P0 定点止血（修死锁、假死、状态残留、错误吞没）→ P1 契约与任务流局部重构（分组视图模型、单次确认流、async IPC + `CommandError`）→ P2 桌面自适应工作台与视觉规范重塑（保留深色+蓝紫主色，不换品牌）→ 门禁与真机验收。
- **规模判断**：约 60% 是定点修复与配置/死代码清理，40% 集中在上述 4 个接缝的局部重构；不需要换框架、不需要换后端语言、不需要改存储位置与 HMAC/DPAPI 方案。

---

## 1. 证据边界与基线门禁

### 证据来源（严格区分）
1. **用户实机截图**（`1914×1057`，Windows 桌面软件最大化、普通用户权限、4 条真实备份、带红/黄标注）：用户提供并标注的现场截图（原始图片不入库）。
2. **本轮浏览器渲染截图**：同仓库 `v3.0.1` 前端源码在 Vite dev + Playwright Chromium 下渲染（IPC 用 mock，合成 9 条备份、普通权限、合成 GUID，**未写入真实数据**）。文件位于 `.audit/review-3.0.1-shots/`（`wide-1914x1057.png`、`-full.png`、`laptop-1366x768.png`、`tauri-default-900x700.png`、`tauri-min-700x500.png`、`modal-replace-700x500.png`、`narrow-480x800.png`、`metrics.json`）。
3. **独立评审**：已派两名无制作历史的子代理（`ui-visual-reviewer` 盲审截图、不读源码；`ux-flow-reviewer` 独立走查源码与任务流），均按只读纪律完成，结论已交叉复核并入本报告；两份独立报告的分歧处（如 CLI 输出可见性、快照残留处理）以本报告的实测结果为准。
4. **未做**：未触发真实 UAC 弹窗、未写真实注册表、未在 NVDA/JAWS 读屏下实测；`shoot.mjs` 未运行（截图用 Playwright 直接采集，故无 `shoot.mjs lint` 报告）。

### 本机实测基线门禁（2026-12-25）
| 检查 | 命令 | 实测结果 |
| --- | --- | --- |
| ESLint | `npm run lint` | 通过（exit 0） |
| TS 类型检查 | `npm run typecheck` | 通过（但只覆盖 `src/**`，见 §5 测试盲区） |
| Vitest + 覆盖率 | `npm run test:coverage` | **91/91 通过**；行 93.48%、函数 94.01%、语句 92.39%、分支 **80.96%**（门槛 80%） |
| Playwright E2E | `npm run test:e2e` | **3/3 通过**（仅 mock IPC 冒烟） |
| Rust fmt / clippy / test | `cargo fmt --all -- --check`、`cargo clippy --all-targets --all-features -- -D warnings`、`cargo test` | 全过（clippy exit 0；**38/38 测试通过**，默认走 `FakeRegistry`）；但 Cargo 每次输出告警：`profiles for the non root package will be ignored` |
| 依赖漏洞 | `npm audit --registry=https://registry.npmjs.org --audit-level=high` | **0 high / 0 critical / 4 moderate**（`minimatch`/`glob`/`editorconfig`/`js-beautify` 传递依赖）。注：本机默认 registry 指向 npmmirror，直接 `npm audit` 会 404，CI 默认源不受影响 |
| 临时 TDD 复现 | 注入 7 个针对缺陷的失败测试到 `machine_id.rs` / `helper.rs` 运行后还原 | **7/7 按预期失败**，精确暴露缺陷（详见 §4 各条引用）；日志 `.audit/review-3.0.1-repro-tests.log`、`.audit/review-restore-block.log`、`.audit/review-preview-lost.log` |

---

## 2. 图片四条备注逐条裁决

| 图片标注 | 裁决 | 证据与真正成因 |
| --- | --- | --- |
| **① 「没有自适应布局」** | **属实（准确说是“横向半自适应、纵向完全不自适应”）** | 【已验证】`App.vue:13`、`AppHeader.vue:3`、`AppFooter.vue:3` 均固定 `max-w-5xl`（1024px）。在 1914 宽视口下实测 `mainWidth=1024`、`mainLeft=445`，两侧合计 **890px 纯黑空白（占宽 46.5%）**。而 `1914×1057`、`1366×768`、`900×700`、`700×500` 四种视口的整页高度 `docHeight` **恒定 1323px**，备份列表永远是固定 `max-h-[320px]` 的内滚动窗（`BackupList.vue:57`）。默认窗口 `900×700` 首屏第一条备份在 y=760（屏幕外），**0 条备份可见**；最小窗口 `700×500` 三个主操作按钮被底边切一半，权限说明与列表全在屏外（`tauri-default-900x700.png`、`tauri-min-700x500.png`）。横向不溢出（各视口 `scrollWidth` 等于视口宽）但核心工作区严重下沉。 |
| **② 「缺少从备份列表直接恢复的按钮」** | **“功能不存在”不属实；“用户找不到、认不出、首屏看不到”完全属实** | 【已验证】每行第 3 个按钮就是恢复（`BackupList.vue:135-144`，`handleRestore` 在 `:225-265` 调后端 `restore_backup`）。用户看不到的原因有 5 个叠加：① 4 个行尾按钮全是 32×32 无文字浅灰细线图标（实测 `text=""`），恢复用 `RotateCcw` 像刷新；② 首行（`equalsCurrent`）恢复按钮禁用且 `opacity: 0.3`，而其它 3 个图标很清晰，用户以首行判断全表；③ `Button.vue:22` 同时写了 `disabled:pointer-events-none` 和 `disabled:cursor-not-allowed`，前者使鼠标穿透，`cursor-not-allowed` 永不生效，禁用的 `title` 提示「该快照已是当前机器码」也悬停不出来；④ 后端按插入顺序返回（旧→新，截图 `21:29→21:41→22:05` 证实），最新记录排在 320px 内嵌窗底部；⑤ 点行只画一圈蓝框（`selectedBackupId`），`selectedBackup`（`backup.ts:22`）没有任何组件消费，选中后没有操作栏。 |
| **黄框圈出的行尾 4 图标操作区** | **控件层级设计不成立（属实）** | 【已验证】「编辑备注 / 复制 / 恢复 / 删除」四个 32×32 图标同色（`text-slate-400`）同尺寸紧邻（`BackupList.vue:116-154`），核心动作「恢复」与次级「复制」和危险「删除」无区分，行内垃圾桶也是灰色，紧贴恢复按钮右侧，存在误删风险。 |
| **③ 「每次生成、自定义替换后，都会备份更换前的机器码，即使已经存在」** | **现象属实；但写前快照策略本身不应取消，问题出在列表展示、顺序与重复来源放大** | 【已验证】每次成功写入新增 1 条 `preReplace` 写前快照 + 1 条 `postReplace`「替换后记录」（`machine_id.rs:472-483`、`:626-673`），**列表净增 2 行**；下一次操作的 `pre` 又会把上一个新 GUID 再存一遍。`machine_id.rs:879-898` 单测 `write_always_creates_a_fresh_preimage_even_when_guid_was_backed_up` 刻意保证写前快照不因 GUID 已存在而跳过——**这是防“把刚被别人改过的值覆盖掉”的安全底线，不能为了去重砍掉**。另外用户输入的操作说明只挂在旧 GUID 的 `pre` 记录上，新 GUID 的 `post` 记录备注为空（复现测试证实），5 种原因胶囊混排且无筛选/分组。 |

---

## 3. 重构优先级总览

- **P0（安全/数据可恢复性/可用性阻断，先修）**：§4.1–§4.7（恢复死锁、主线程假死与助手响应缺失、错误码被吞、原始字节恢复被拦、预览提前消费、前端 `isLoading` 非响应式与错误污染、备份加载失败伪装成空库）。
- **P1（结构局部重构与任务流改造）**：§5 与 §7 中后端存储访问 N+1、排序/备注归属/分组投影、IPC `CommandError` 与 async、预览生命周期、备份保护口径、`.bak` 回读、`GLOBAL_SERVICE` 缓存 Err、前端 store 错误拆分与对话框基座。
- **P2（视觉工艺、文案与工程卫生）**：§6 UI/UX 视觉规范与自适应细节、§8 构建配置/死依赖/测试门禁/README 同步。

---

## 4. P0 严重缺陷清单（附复现证据与最小修复方向）

### 4.1 `inconsistent` 恢复闭环死锁：界面指引的命令必然失败，且弹窗关闭后反复复发
- 【已验证：代码】
  - `src/App.vue:79-95`：遇到 `inconsistent`/`interrupted` 弹窗写“请根据备份 ID 使用独立恢复入口：`MachineID-Manage.exe --restore ${recovery.backupId}`”，随后无论用户点「确定」还是点遮罩关闭（`AlertDialog.vue:7` `@click="closeAlert"`）都执行 `await machineIdStore.acknowledgeRecovery()`，删除 `recovery-report.json` 并清空 `recoveryReport`。
  - `src-tauri/src/machine_id.rs:455-458`：`execute_transaction_locked` 一进来就调用 `recover_pending_locked()`，若报告为 `Inconsistent` 直接返回 `Err(PendingRecovery)`。`restore_backup`（`:438`）与 `write_machine_guid`（`:407`）**共用这一个函数**；CLI `--restore`（`main.rs:299-304` → `app.restore_backup`）也走这里。
  - `machine_id.rs:701-703` 与 `:721-728`：`recover_pending_locked` 只对 `Committed`/`RolledBack` 提前返回，对 `Inconsistent` 每次都重新读注册表（值仍不等于原值也不等于目标值）并**重写 `recovery-report.json`**。`acknowledge` 只删报告不处理 journal，因此下次启动或下次调用 `get_recovery_status_command` 报告再次复活。
  - `README.zh-CN.md:230-232` 写着“先和独立的系统备份核对，再使用显示的备份 ID”同时又说“未解决的 `inconsistent` 状态只会被报告，不会被绕过”——文档与 UI 指引本身自相矛盾。
- 【已验证：复现测试（先失败后还原）】
  - 测试 `repro_inconsistent_blocks_restore_and_resurrects_after_ack`：失败于 `ACK后journal仍为Inconsistent，recover_pending再次生成恢复报告`（`machine_id.rs` 临时行 1339）。
  - 测试 `repro_restore_blocked`：独立运行证实 `restore_backup(pre_id)` 返回 `Err(PendingRecovery("启动恢复：当前值既不是原值也不是目标值，已锁定写入，请人工确认恢复。"))`（`.audit/review-restore-block.log`）。
- 【连带问题】普通权限下点「恢复/替换」时，`write_machine_guid`（`:393`）和 `restore_backup`（`:417`）**在检查 `PendingRecovery` 之前先弹 UAC**，用户同意 UAC 后才在 `:455` 被锁拒绝；失败原因经 helper 又被吞成“提权助手未能完成操作”。
- 修复方向：见 §7.2（引入显式授权的恢复通道 + journal 终结态 + UAC 前轻量预检 + 应用内常驻恢复卡片，禁止关闭即销毁现场）。

### 4.2 同步 Tauri 命令 + 助手 120 秒轮询阻塞主线程；助手早期失败根本不写响应文件
- 【已验证：代码 + Context7 源码核实】
  - `src-tauri/src/main.rs:41-297` 所有 `#[tauri::command]` 都是普通同步 `fn`。Tauri v2 宏对同步命令生成同步 inline 调用（Context7 `/tauri-apps/tauri`：`crates/tauri-macros/src/command/wrapper.rs` 的 `kind.block(result, resolver)` 在收到消息的主线程执行），不经过 `async_runtime::spawn`。
  - `src-tauri/src/helper.rs:19` `RESPONSE_TIMEOUT = 120s`；`:189-227` 在主线程循环 `thread::sleep(Duration::from_millis(80))` 等 `.response.json`。即 UAC 等待期间 WebView 最长假死 120 秒，loading 动画停转、点击积压。
  - `helper.rs:241-263` `handle_request`：读文件、JSON 解析、`validate_data_dir`、`IntegrityKey::load_existing`、`verify_request` 任一步失败，都直接返回 `Err`，由 `run_helper_from_path`（`:231-239`）返回退出码 1，**完全不写 response 文件**（只有走到 `process_request` 的 `:310-313` 才写响应）。父进程对这些“根本没执行”的错误会**干等满 120 秒**再报“等待管理员提权助手响应超时；若已写入，下次启动会按操作日志核对”（`:222-223`），文案还误导用户以为可能写了一半。
  - `helper.rs:220-225` 超时分支只删除 `request_path`：如果用户此时才点 UAC「是」，助手启动读不到请求文件直接退出且不写响应，界面却已报超时，用户极可能重试造成后续误写。另外父进程没有子进程句柄，无法感知助手提前退出。
- 【推断】（机制成立，未实机计时测窗口“未响应”标题）最大化/最小化或拖动窗口期间触发 UAC，界面卡顿感与系统忙等一致。
- 修复方向：见 §7.3（async command + `spawn_blocking`；`ShellExecuteExW` 拿 `hProcess` 监控助手进程退出并立即报错；`handle_request` 所有阶段都保证写回结构化失败响应；超时处理改为标记取消而非直接删文件）。

### 4.3 提权路径吞掉全部业务错误码；IPC 只返回字符串，前端无法分支处理
- 【已验证：代码】
  - `model.rs:59-82` 精心定义了 `BackupError::kind()`（如 `targetSameAsCurrent`、`sourceChanged`、`elevationCancelled`、`pendingRecovery`），但 `main.rs:27-30` 的 `command_error` 只把它写进 `warn!` 日志，对前端返回 `error.user_message()` 字符串（`Result<T, String>`）。
  - `helper.rs:296-308` 助手失败分支把 `error` 转成 `user_message()` 字符串、`status: None`、丢掉 `kind()`；父进程 `helper.rs:204-205` 再把它包成 `BackupError::HelperProtocol(error)`；而 `model.rs:119` 对 `HelperProtocol(_)` 统一返回 `"提权助手未能完成操作，请重试或查看应用日志"`，内部传入的具体 `user_message` 字符串直接被丢弃！
- 【已验证：复现测试】`repro_parent_wraps_business_error_as_generic_helper_protocol` 失败：`提权助手业务错误被吞成通用错误: 提权助手未能完成操作，请重试或查看应用日志`（`.audit/review-3.0.1-repro-tests.log`）。
- 后果：普通用户（默认就是普通权限）遇到“目标与当前相同”“源值被外部改动”“未决恢复锁”“备份已损坏”等，在 UAC 之后全部只看到“提权助手未能完成操作，请重试”，反复重试无用。
- 修复方向：见 §7.4（`CommandError { code, message, status, currentGuid }` + helper `error_code` 透传）。

### 4.4 原始字节/大小写不同的快照被当成“当前值”禁止恢复，违反无损还原承诺
- 【已验证：代码】
  - `model.rs:151-168` `as_guid()` 会去掉尾部 `\0` 并调用 `canonical_guid` 转成大写；`machine_id.rs:126` `equals_current = valid && current_guid == Some(record.guid.as_str())` 比较的是归一化大写字符串而非原始 `RawRegistryValue`（`value_type + raw_data_hex`）。
  - `machine_id.rs:465-467` 事务入口判断 `if original_normalized == target_normalized { return Err(BackupError::TargetSameAsCurrent); }` 也用归一化大写字符串比较，尽管 `restore_backup` 的目标 `target` 是精确的 `record.raw_value()` 原始字节（`:436`）。
  - 结果：注册表当前值若是小写 `550e8400-...` 而快照存的是大写原始字节，列表会把它标成 `当前值` 并禁用恢复按钮，点恢复也被 `TargetSameAsCurrent` 拒绝——承诺的“恢复精确原始字节、大小写、类型”（`README.zh-CN.md:172`）在大小写场景失效。
- 【已验证：复现测试】`repro_case_only_raw_difference_cannot_be_restored` 失败：`大小写不同但规范化GUID相同，却被标记为equalsCurrent=true从而禁用恢复按钮`（`.audit/review-3.0.1-repro-tests.log`）。
- 最小修复：`equals_current` 与 `TargetSameAsCurrent` 均改为比较 `RawRegistryValue`（`value_type` 和原始 `raw_data_hex` 字节相等），而不是 `as_guid()`。

### 4.5 一次性预览在权限检查/UAC 之前就被消费，失败后留在弹窗重试必报错
- 【已验证：代码】`machine_id.rs:210-226` `consume_preview` 在 `:221` 执行 `pending.take()`（先拿走再判过期）；`generate_from_preview` 在 `:233` 调它，早于 `:236` 的 `check_write_access()` 和 `:239` 的 `run_elevated_operation()`。一旦非管理员权限、UAC 取消、UAC 超时或 `SourceChanged` 中止，预览已经没了；`GenerateModal.vue:169-181` 失败分支不刷新 `previewId`/`generatedGuid`，弹窗里仍显示同一个 GUID 和可点的「确认替换」按钮。
- 【已验证：复现测试】`preview_consumed_before_permission_check` 失败：第一次写入失败，第二次用同一 previewId 立即返回 `Err(PreviewNotFound)`（`PREVIEW_LOST_ON_FAILED_ATTEMPT: Some(PreviewNotFound)`，`.audit/review-preview-lost.log`）。
- 另外预览 5 分钟过期（`machine_id.rs:20` `PREVIEW_TTL_MS`），弹窗无倒计时，久置后点确认才报过期。
- 修复方向：写入提交成功（含提权返回 committed 结果）后才消费 preview，或失败/过期时自动 `refreshPreviewGuid()` 并显示有效期倒计时（见 §7.4/§7.7）。

### 4.6 前端写入状态与错误状态污染（UAC 取消导致当前机器码从主卡消失、变红）
- 【已验证：代码】
  - `src/components/modals/ReplaceModal.vue:144`：`const { isLoading } = machineIdStore;` 直接解构 Pinia setup store，拿到的是初始布尔值 `false` 而非响应式 ref（对比 `GenerateModal.vue:106` 正确用了 `storeToRefs`）。所以 `ReplaceModal` 的「替换中...」、loading 图标和禁用逻辑（`:113,118-123`）**永远不会生效**，写入全程可重复点确认、可点取消/遮罩/X 关窗。
  - 关闭路径不查忙状态：`ReplaceModal.vue:7,29`（遮罩和 X）、`GenerateModal.vue:7,29,76`（遮罩、X、取消）在写入中也直接 `close()`；关闭不会取消后端正在进行的写入。
  - `src/stores/machineId.ts:141,164` 把写事务失败/`ElevationCancelled` 写进统一的 `error` ref；`CurrentMachineId.vue:32` 用 `v-else-if="error"` 且排在 `:37` 的 `v-else-if="currentGuid"` **前面**——用户只是在 UAC 弹窗点了「否」取消，当前 MachineGuid 卡片整块变成红色错误文本，`StatusBar.vue:55,62` 也同步变红「发生错误 / 错误」，直到手动点刷新。`readMachineId` 失败时还会清空已知正确的 `currentGuid.value = ''`（`machineId.ts:55`）。
- 修复方向：`ReplaceModal` 改 `storeToRefs`；拆 `readError` 与 `lastOperationResult`；当前值卡永远优先显示 `currentGuid`，写操作结果用卡片上方内联条/toast；`ElevationCancelled` 归为中性提示不标红；统一全局操作忙锁（见 §7.7）。

### 4.7 备份库加载/损坏失败被渲染成「暂无备份」，误导用户以为数据已丢
- 【已验证：代码】`src/App.vue:67` 忽略 `backupStore.loadBackups()` 返回值；`src/stores/backup.ts:54-57` 捕获异常只写 `backupStore.error`；`BackupList.vue:49-55` 只看 `!hasBackups` 渲染「暂无备份 / 点击“备份机器码”创建经过校验的原始值快照」，完全不渲染 `backupStore.error`，且 `:20` 在有异常时隐藏「导出」按钮。若 `backups.json` 损坏或 schema 版本不符（`storage.rs:224,227` 抛 `StorageError`），用户看到的是空库引导，没有任何「数据文件损坏、请勿覆盖、立即重试/检查路径」提示。
- 修复方向：`BackupList` 显式读取 `backupStore.error`，非空时渲染错误告警卡（显示脱敏错误摘要、数据目录位置、「重试加载」按钮，不进入空态分支）；导出可用性不依赖 `hasBackups` 单行判断（无有效备份时后端给明确提示即可）。

---

## 5. P1/P2 后端、前端状态与工程质量审查（非视觉类）

### 5.1 备份存储、事务与完整性
1. **`list_backups` 是 O(N²) 磁盘读取且最旧在前**【已验证：代码+实测】。`machine_id.rs:279-290` 按 `store.backups`（`push` 追加在 `:154`，即插入顺序）原样返回；`item_for`（`:120-124`）对**每一条记录**都执行一次 `BackupStore::load(&self.paths)` 读盘解析整个 JSON。列表有 N 条就读 N 次全库。`append_record_locked`（`:144,161,166`）单次插入又连续 load→save→reload→`item_for`（再 load）共 3 次全库读。实测 200 条记录下仅 `list_backups()` 在 debug 构建耗时约 **671–726ms**（随 N 平方增长）。同时 `list_backups` 返回最旧在前，而 `backup.ts:70` 手动备份后又用 `unshift` 插最前，下次刷新/恢复后顺序跳变（E2E mock 在 `e2e/smoke.spec.ts:49` 用 `[backup, ...backups]` 新在前，恰好掩盖了真实后端升序 bug）。
2. **操作说明挂错记录 + 中止残留行**【已验证：代码+复现测试】。
   - `machine_id.rs:481` 把 `description` 传给旧值 `pre_record`，`:668` 给新值 `post_record` 传 `None`；而 `ReplaceModal.vue:95` placeholder 写的是「为什么要替换这个机器码」。复现测试 `repro_replace_description_not_on_post_record` 失败（`left: None, right: Some("换机备注")`）。
   - `machine_id.rs:479` 先落盘 `pre_record`，`:485-488` 才做二次读比对，若发现 `SourceChanged` 直接返回 `Err`，留下 1 条 `pre` 记录。复现测试 `repro_source_changed_leaves_orphan_pre_backup` 证明该中止路径列表 `len=1`（`left: 1, right: 0`）。**注意**：按既定安全规范「先拍快照落盘、再确认源值未变」，这条快照本身有其审计价值，不建议简单删掉文件记录，而应在 UI 归组里标为「因源值变化已中止（未写入）」或归入操作组，不再以孤立普通备份行出现。
3. **「最后一份安全备份」保护口径反了**【已验证：代码】。`machine_id.rs:340-349` 只保护 `equalsCurrent`（与当前机器码相同）的最后一份备份；但 UI 又禁止恢复 `equalsCurrent` 的行（`BackupList.vue:139`）——等于重点保护了一份“当下最不需要用来回滚”的快照，而真正用于找回旧机器码的非当前快照可以随便删。且后端只检查前端传来的布尔参数 `confirm_last`（`main.rs:103,113`），不是独立授权。建议保护口径改为「至少保留 N 份有效可恢复快照 / 删除当前唯一回滚点时必须显式确认」，并在清空时列出将删除的快照数。
4. **`.bak` 写了从不读 + `GLOBAL_SERVICE` 把一次性初始化失败永久缓存**【已验证：代码】。`storage.rs:130-155` 每次 `atomic_write` 保留 `.bak`，但 `BackupStore::load`（`:217-232`）、`read_journal`（`:401-410`）、`read_recovery_report`（`:419-428`）在主文件损坏时不尝试 `.bak`，直接报 `StorageError`。`machine_id.rs:22-31` 用 `lazy_static` 缓存 `Result<MachineIdService, String>`：首次初始化若因临时权限/磁盘占用失败，整个进程生命周期内永远返回同一个 `StorageError`，只能重启进程。
5. **导入/导出与值校验细节**【已验证：代码】。
   - `storage.rs:371-373` 导入传输包时把 `note.clone()` 原样写入 `store.notes`，不像 `append_record_locked`（`machine_id.rs:158`）和 `update_backup_description`（`:304`）那样 trim 并截断 200 字——外部文件可塞入单个 10MB 备注（上限 `MAX_IMPORT_BYTES=10MB`）。
   - `storage.rs:285-289` 导出静默丢弃校验失败记录，`BackupList.vue:324` 只说「已导出 N 条有效备份」，不告诉用户排除了几条损坏记录。
   - 导入是整批校验、最后一次性 `store.save`（`storage.rs:379-381`），不会写一半污染磁盘——这一点是好的；但任意一条 ID 冲突（`:365`）或格式问题（`model.rs:95` 统一文案）都被用户感知为「备份文件已损坏」，未区分「记录冲突」与「文件损坏」。
   - `BackupRecord::verify()`（`model.rs:354-378`）不校验 `registry_path` / `registry_view` 字段；`integrity.rs:15` 注释写密钥“protected with DPAPI (current user)”，实际 `:142,162` 用的是 `CRYPTPROTECT_LOCAL_MACHINE`（README:168 写对了，代码注释错了；LOCAL_MACHINE 也是跨管理员账号 UAC 助手能解密的必要条件，需保留但改准注释）。

### 5.2 前端状态、对话框与任务流
6. **多行文本在弹窗里被折叠成一段，代码/哈希无断词**【已验证：代码+浏览器实测】。`ConfirmDialog.vue:25` 与 `AlertDialog.vue:25` 的 `<p>` 只有 `text-slate-400 text-sm leading-relaxed`，缺 `whitespace-pre-line break-words`。Playwright 实测 `getComputedStyle(p).whiteSpace === "normal"`、`innerText.includes('\n') === false`。`App.vue:71-82` 的恢复详情、`GenerateModal.vue:152` 的新旧 GUID 对比、`BackupList.vue:324` 的 64 位 SHA-256 全部连成一段或存在横向撑破风险。
7. **弹窗无 ARIA/焦点管理/Esc/最大高度滚动**【已验证：代码+浏览器实测】。4 个弹窗面板（`ConfirmDialog.vue:12`、`AlertDialog.vue:12`、`ReplaceModal.vue:12`、`GenerateModal.vue:12`）无 `role="dialog"`、无 `aria-modal`、无 `max-h`/`overflow-y-auto`。浏览器实测打开「确认随机生成」后 `activeElement` 仍是背景里的「随机生成」按钮，按 Escape 后确认框依然开着（`.audit/check-dialog-a11y.cjs`）。`ReplaceModal` 在 `isValid=true` 多出预览块（`:105-108`）后高度超过 500px，700×500 下顶部或底部按钮会被推出视口且无法滚入。
8. **`dialogStore` Promise 重入泄漏与死状态**【已验证：代码】。`src/stores/dialog.ts:38-52, 84-95` 若在前一个 confirm/alert 未关时再次调用，`confirmResolver = resolve` / `alertResolver = resolve` 直接覆盖旧 resolver，前一个 `await showAlert(...)` **永久挂起**（例如 `GenerateModal.vue:165-167` `await showSuccess` 后的 warnings 提醒可能因此不执行）。`setLoading`（`:77`）全仓库无任何调用方，`ConfirmDialog` 的 loading 状态是死代码。
9. **随机生成三层前端确认 + 高频微反馈全部弹模态框**【已验证：代码】。随机生成流程：`ActionPanel.handleGenerate` 先 `showConfirm('确认随机生成')`（`:119-130`）→ 开 `GenerateModal` → `handleGenerate` 再 `showConfirm('最终确认')`（`GenerateModal.vue:150-157`）→ UAC → 成功 `showSuccess`。复制当前 GUID、刷新成功、复制备份 GUID、保存备注成功全部弹 `showSuccess` 模态框（`CurrentMachineId.vue:79,88`、`BackupList.vue:209,219`），每次都要多点一次「确定」。
10. **双 `isLoading` 各管各的，导致加载闪烁和并发误触**【已验证：代码】。
    - `ActionPanel.vue:103` 只解构 `machineIdStore` 的 `isLoading` 禁用三个主按钮，所以 `backupStore.isLoading`（手动备份/列表加载/导入导出）进行中主按钮仍可点；反过来 `CurrentMachineId` 点「刷新」（只读）和 `PermissionBadge` 点权限检测（`machineId.ts:78`）都会占用 `machineIdStore.isLoading`，导致 `ActionPanel.vue:54,73` 权限横幅因 `!isLoading` 短暂消失又出现（版面跳动），`PermissionBadge.vue:52` 也跟着闪「检测中」。
    - `BackupList.vue:139` 恢复按钮只看 `backupStore.isLoading`，在 `machineIdStore` 写注册表时仍可点，要到 UAC 之后才由后端报 `OperationBusy`；`导出/导入/清空`（`BackupList.vue:19-45`）完全没绑 `:disabled`。
11. **前端预检比后端松，放行了必然失败的目标值**【已验证：代码】。`src/utils/index.ts:18-20` `isValidGuid` 只查 36 位正则；`ReplaceModal.vue:156,182-183` 对全 0、全 F 或与当前值相同的 GUID 都亮绿勾「GUID 格式正确」并放行到「最终确认」甚至 UAC；后端 `model.rs:198-206` 拒全 0/全 F、`machine_id.rs:465` 拒同值，再叠加上 §4.3 的错误吞没，普通权限用户最后只看到「提权助手未能完成操作」。
12. **权限与页脚细节**【已验证：代码】。
    - `PermissionBadge.vue:2-7` 是 `<div @click class="cursor-pointer">`，键盘 Tab 不可达、无 Enter/Space；普通权限点击后弹绿色对勾 `showSuccess('需要时再提权', ...)`（`:94`）语义不当；已是管理员点击则两个分支都不进、无任何反馈。`machineId.ts:37` `canModify = computed(() => hasPermission.value)` 命名有误导（普通权限同样可修改，仅多一次 UAC）。
    - `AppFooter.vue:15,17`「帮助文档」「关于」有 `cursor-pointer hover:` 但没有任何 `@click` handler，是纯假入口；项目未装 shell/opener 插件。

### 5.3 构建配置、平台与工程卫生
13. **Release 优化 profile 放错位置，整个 release 优化配置被 Cargo 忽略**【已验证：Cargo 实测告警】。`src-tauri/Cargo.toml:42-47` 定义了 `[profile.release]`（`lto=true`、`opt-level="z"`、`codegen-units=1`、`strip=true`、`panic="abort"`），但它是 workspace 成员而非根包，根 `Cargo.toml:1-17` 没有 `[profile.release]`。每次运行 cargo 都打印 `warning: profiles for the non root package will be ignored, specify profiles at the workspace root`。实测本机 `target/release/machineid-manage.exe` 大小 **11,870,208 字节（约 11.3 MiB）**，未享受到声明的 strip/LTO/z 优化。另外 `panic = "abort"` 对本项目提权助手尤其危险：一旦助手 panic 进程直接 abort，连错误响应文件都不会写，会触发 §4.2 的 120 秒干等——建议不要把 `panic = "abort"` 迁入根 profile（或配合 `catch_unwind` 后再评估）。
14. **`.cargo/config.toml` 把构建锁死在 `x86-64-v3`（AVX2），并含无效镜像表与关闭吊销检查**【已验证：文件 `/.cargo/config.toml`】。
    - 第 2 行 `rustflags = ["-C", "target-cpu=x86-64-v3"]` 会随仓库对所有本机与 CI release 构建生效。`x86-64-v3` 要求 AVX2/BMI2/FMA（2013 Haswell 之后），发给仍在用更老 CPU 的用户会直接 **illegal instruction 崩溃**，与通用 Windows 工具定位不符。
    - 第 10-11 行写的是 `[sections] crates-io = { replace-with = "ustc" }`：Cargo 源替换的配置节是 `[source.crates-io]`，`[sections]` 是无效节（只是被静默忽略的未知表），USTC 替换根本没生效。
    - 第 7-8 行 `check-revoke = false` 全局关闭 TLS 证书吊销检查，若为绕本机代理/企业网问题临时添加，不建议长期提交。
15. **死依赖、死 feature、死平台代码与死样式**【已验证：grep 全仓库】。
    - `package.json` 中 `vue-router`、`@vueuse/core` 零引用；`radix-vue` 装了但弹窗全手写（建议直接用它的 Dialog 基座，或删包，二选一，别留着不用）；devDependencies 里 `@vitejs/plugin-vue-jsx` 未在 `vite.config.ts:2-8` 挂载。
    - `src-tauri/Cargo.toml:14` 开启 `features = ["tray-icon"]`，但 `src-tauri/src` 无任何托盘代码；根 `Cargo.toml:17` `anyhow` 在依赖表无 crate 使用（workspace 定义未被继承引用）。
    - `src-tauri/src/platform/windows.rs`、`linux.rs`、`macos.rs` 都是 2 行注释占位文件；非 Windows `check_admin_permissions`（`permissions.rs:110-150`）返回 uid 结果，但非 Windows 注册表后端固定 `UnsupportedPlatform`（`registry.rs:114-130`），`tauri.conf.json` 又只打包 `msi`/`nsis`——Windows-only 产品保留半套类 Unix 权限分支徒增噪音。
    - `permissions.rs:82-108` 权限检测打开 HKLM 用 `KEY_WRITE`（不带 `KEY_WOW64_64KEY`），而真实写注册表 `registry.rs:54` 用 `KEY_WRITE | KEY_WOW64_64KEY`；变量名叫 `hkcu` 实际打开的是 HKLM（`:86`）。两套权限检查建议合并复用 `RegistryBackend::check_write_access()`。
    - `src/styles/index.css` 手写了大量零引用类（`grep` 在 `.vue/.ts` 中仅 2 处命中）：`.status-badge`、`.input-glow`、`.list-item-hover`、`.pulse-ring`、`.text-gradient`、`.backdrop-blur-fallback`、`.animate-slide-in`、`.animate-scale-in`、`.animate-float`、`.animate-glow` 等；`tailwind.config.js:52` 的 `tailwindcss-animate` 也没有任何 `animate-in`/`zoom-in` 类引用。另外 `App.vue:14-18` 与卡片自身根节点重复叠加 `animate-fade-in-up` 和 `animation-delay-*`（`.page-enter` 在 `index.css:386` 又加一层）。

### 5.4 测试与 CI 盲区（为什么 91+38 个测试全绿仍然漏掉上述严重 bug）
- 【已验证：配置】`tsconfig.json:32` 只 include `src/**/*.ts` 与 `.vue`，`tsconfig.node.json:9` 只 include `vite.config.ts`——**`tests/`、`e2e/`、`vitest.config.ts`、`playwright.config.ts` 都不在 `npm run typecheck` 内**，CI 的 `npm run typecheck` 测不到测试代码里的类型错误。
- 【已验证：mock 失真】`e2e/smoke.spec.ts:49` 的 `list_backups` mock 用新在前 `[backup, ...backups]`，真实 `list_backups` 却是旧在前；`tests/fixtures/transaction-outcome.json` 只校验了成功 `committed` 一种形状的序列化，没有覆盖 `inconsistent`/`rolledBack` 或 `CommandError` 契约（唯一契约测试在 `model.rs:505-524`）。
- 【已验证：断言只测内部状态不测用户可用性】`tests/unit/components/BackupList.spec.ts:67-68` 只断言筛选出的按钮 `disabled` 属性，没有断言「恢复」对用户可见可识别；恢复按钮测试全部用 `title` 属性反查元素（`:86,163,189`），组件换个提示文案测试就找不到，同时却不检查可访问名称（accessible name）。`UiShell.spec.ts` 只测弹窗文本渲染与点击回调，不测焦点锁、Esc、多行换行或重入。
- 【已验证：覆盖率临界贴线】分支覆盖率 **80.96%** 对门槛 **80%** 仅高 0.96%，`machineId.ts` 分支覆盖率仅 54.68%，说明覆盖率门禁没有挡住错误分支与恢复分支的缺失。
- CI（`.github/workflows/release.yml`）门禁阻断性是好的（`release-automation.spec.ts` 也锁住了无 `continue-on-error`）；两点改进建议【已验证：文件】：① 第 11-12 行顶层 `permissions: contents: write` 让 quality/security/test 三个只需读代码的 job 也拿到写 token，建议顶层改 `contents: read`，只在 `create-release` job 上写 `contents: write`；② `security-audit` 每次 `cargo install cargo-audit` 全量源码编译耗时大，建议换预编译安装或缓存。

---

## 6. UI/UX 独立评审整合与具体改造方案（含可直接落代码）

### 6.1 视觉与交互补充问题（除上文已列项外）
以下由独立视觉评审（盲审截图）与主 Agent 复核确认：
- **【严重 S4】自定义替换弹窗输入区误导**【已验证：`modal-replace-700x500.png` + `ReplaceModal.vue:46-83,118-123`】：输入框为空（下方 `0 / 36`）但 placeholder 是一整条完整真实风格的 GUID `550E8400-...`，且恰好与主界面当前 GUID 示例一致；格式说明重复 3 遍（label 后缀、placeholder、下方提示行）+ 两个独占一行的计数器（`0/36`、`0/200`），把弹窗高度撑到约 457px；未输入合法值时「确认替换」仍是高饱和实心红底，禁用态只靠半透明不够直观。
- **【中等】同一界面三套按钮语法、图标颜色打架**【已验证：`ActionPanel.vue:22-48`、`BackupList.vue:18-46`】：`刷新` 是带边框带图标按钮，而 `导出/导入` 是无边框纯文字、`清空` 是裸红字+垃圾桶；`自定义替换` 红渐变按钮里嵌暗红方块和暗红铅笔（`text-red-400` + `bg-red-500/20`，`ActionPanel.vue:45-46`），红底配红图标发闷看不清；`备份机器码` 是灰底绿图标，夹在蓝渐变和红渐变之间像未启用；三张同级卡片头图标分别为蓝/紫/绿，绿色与「校验通过」语义色混淆。
- **【中等】恒真徽章噪音、调试字段外露、对比度不足**【已验证：`BackupList.vue:74-89,107-111`、`ActionPanel.vue:62-67`】：每一行都挂绿框「校验通过」（正常态零区分度，反而最抢眼），而区分重复行最关键的「来源原因」和「用户备注」却是小灰字/伪斜体「无备注」；`registry64 · 1` 直接暴露内部数值类型（`1` 应为 `REG_SZ`）且 `text-slate-600` 偏暗；琥珀提示横幅用暗黄字配暗棕底，对比偏弱；术语「窄权限助手」「当前原始值」普通用户难懂。
- **【中等】删除与恢复同色紧邻、行内无文字说明**【已验证：`BackupList.vue:135-153`】：垃圾桶图标也是浅灰色 `h-8 w-8`，和恢复图标紧邻；恢复禁用行只给 `opacity-0.3` 且 `title` 因 `pointer-events-none` 弹不出。
- **【建议】冗余面板与文案矛盾**【已验证】：底部 `StatusBar.vue` 独占约 80px 高大卡片只显示「系统状态：准备就绪 / 正常」，左侧「准备就绪」与右侧绿点「正常」重复，还容易让人误解为“系统激活/软件授权正常”；页脚 `AppFooter.vue:8`「修改注册表前请备份您的数据」本意是备份个人数据/授权，却和自动保存 MachineGuid 写前快照的说明打架，可改准文案；超窄 480px 下「导出/导入/清空」两字竖排断行（桌面 `minWidth=700` 下不可达，但加 `whitespace-nowrap` 是低成本防线）。
- **视觉保留项（改造时不要破坏）**：深色近黑蓝灰底 + 细描边卡片、蓝（主操作/当前值）/琥珀（权限）/绿（校验与正常）的品牌色框架保留；当前值完整平铺不省略 + 来源路径可见的信息优先级是对的；各视口横向无溢出（`scrollWidth == innerWidth`）的基础盒模型是健康的。项目目前**没有 `DESIGN.md`**，视觉变量分散在 `tailwind.config.js`、`index.css` 和组件内联 class 中——建议本次顺手补一份简短 `DESIGN.md` 锁定色板、按钮变体和列表行规范。

### 6.2 备份列表结构方案选型（已比较安全审计代价）
UX 独立评审比较了三种展示重构路径，结论与主 Agent 一致：

| 展示方案 | 优点 | 风险 / 坑 | 约束条件 |
| --- | --- | --- | --- |
| A. 按 `operationId` 分组为「一次操作卡」 | 一张卡看清 `旧码 → 新码` + 本次说明 + 「恢复到换前」主按钮，最贴合找回心智 | ① v2.2 迁移记录共享同一个 `operation_id: "legacy_import"`（`storage.rs:497`），全按 id 分组会把旧迁移全并成一坨；② 崩溃中断只有 `_pre` 没有 `_post`，只画成对记录会漏掉最关键的写前回滚点 | `legacy_import` 按 `record.id` 独立成组；未配对 `_pre` 单独成组并标「该次操作未完成」，仍可恢复 |
| B. 折叠相同 GUID | 直接消除同码多行观感 | 同 GUID 可能对应不同原始字节（大小写/NUL）和不同备注；把损坏记录折进正常行会掩盖篡改 | 展开必须可见每条时间/备注/字节校验状态；恢复永远绑定具体 `record.id`；`!valid` 不进折叠组 |
| C. 默认只显示“回滚点视图” | 默认列表干净 | 若按 `restorable` 过滤等于没过滤（`machine_id.rs:132` `restorable` 恒等于 `valid`）；若隐藏 `equalsCurrent` 或 `!valid` 会让用户误以为刚做的快照丢了或掩盖损坏 | 默认显示 `manual + pre*` 回滚点，`post` 收进组内明细；提供常驻「查看全部审计记录」开关；损坏记录给出显眼汇总入口 |

**推荐组合：A（分组操作卡）+ C 的明细收纳（`post` 记录收进卡片详情，不单独占主行）**。磁盘全量快照与全量导出完全不变。

### 6.3 桌面自适应工作台布局（落地 Tailwind 骨架）
- **容器与断点策略**（保留 `tauri.conf.json` 的默认 900×700 与最小 700×500，也可顺带把默认窗口调大到 `1024×760`、最小保持 `700×500`）：
  - 统一外层容器：`w-full max-w-[1600px] mx-auto px-4 lg:px-6`（替换写死的 `max-w-5xl`）。
  - **宽屏 `xl:`（≥1280px，覆盖 1366 笔记本与 1920/1914 最大化）**：左右双栏工作台——左栏 `xl:col-span-4`（约 360–420px）放紧凑「当前 MachineGuid」卡 + 「管理操作」卡；右栏 `xl:col-span-8` 放「备份与恢复」面板并撑满剩余高度。最大化时横向空白被利用起来，首屏即可看到列表。
  - **中屏（700–1279px，覆盖默认 900×700 窗口）**：紧凑单栏——当前 GUID 压缩为单行/两行紧凑条（去掉大 code-block 内部多余留白和泛化副标题），三个主按钮紧随其下，权限提示压成一行 12px 窄条；压缩卡片内边距（`p-4` 替代 `p-6`）、间距（`space-y-4` 替代 `space-y-6`）、main `py-4` 替代 `py-8`；删除底部独立 `StatusBar` 大卡片（把状态并入当前值卡副标题）。目标：`900×700` 首屏完整露出至少 2–3 条备份卡片。
  - **纵向滚动**：工作台外层使用 `h-dvh flex flex-col overflow-hidden`（或 `min-h-dvh` + 右栏独立滚动），列表区域用 `flex-1 min-h-0 overflow-y-auto` 取代写死的 `max-h-[320px]`，**只保留列表一个滚动容器**，消除外层页面与内层列表双滚动（此模式需同步把 `App.vue:2` 的 `overflow-hidden` 和弹窗 Portal 解耦好——弹窗已经 Teleport 到 body，不受影响）。

可直接替换 `App.vue` 主体布局参考：
```vue
<template>
  <div class="h-dvh flex flex-col overflow-hidden bg-[#070b14] text-foreground">
    <AppHeader class="shrink-0" />
    <main class="flex-1 min-h-0 w-full max-w-[1600px] mx-auto px-4 lg:px-6 py-4">
      <div class="h-full grid grid-cols-1 xl:grid-cols-12 gap-4">
        <!-- 左栏：当前值 + 操作（宽屏占 4 列） -->
        <div class="xl:col-span-4 flex flex-col gap-4 min-w-0">
          <CurrentMachineId />
          <ActionPanel />
        </div>
        <!-- 右栏：备份与恢复撑满剩余高度（宽屏占 8 列） -->
        <section class="xl:col-span-8 min-h-0 glass-card rounded-2xl p-4 flex flex-col">
          <BackupList class="contents" />
        </section>
      </div>
    </main>
    <AppFooter class="shrink-0" />
    <!-- 弹窗组件保持不变，统一走重构后的 BaseDialog -->
  </div>
</template>
```
注：上例 `BackupList` 建议直接改为不再自带外层 `<section>` 卡片（拆成面板头部工具栏 + 筛选栏 + `flex-1 min-h-0 overflow-y-auto` 列表体 + 底部统计条），比用 `class="contents"` 更干净。

### 6.4 备份列表行与操作卡重设计（可直接参考的字段与按钮规范）
- **默认视图**：顶部工具栏为「备份与恢复」标题 + 数量说明（如「回滚点 5 · 全部快照 12」）+ 搜索框（按 GUID/备注过滤）+ 筛选下拉（`回滚点（默认）` / `手动备份` / `全部审计记录`）+ 次级描边按钮「导出」「导入」+ 分隔线 + 危险次级描边红按钮「清空」（`whitespace-nowrap shrink-0`）。
- **操作卡结构（按 `operationId` 分组后）**：
  - 标题行：`旧 GUID（等宽 slate-300）→ 新 GUID（等宽蓝/白加粗）`，右侧主按钮 **「恢复到换前」**（带明确文字 + `RotateCcw` 图标，`h-9 px-3 text-xs` 蓝色描边/浅底按钮，绑定该组 `preBackup.record.id`）。
  - 次信息行：`换前自动保护 · 2026-12-25 22:05` · `备注：xxx`（有备注才显示，无备注不留「无备注」）；右侧次级小图标按钮「复制新码」「备注」「删除」（删除用 `text-red-400 hover:bg-red-500/10` 并与恢复拉开 `gap-3` 或放进次级菜单）。
  - `post` 快照（本次更换结果）折叠在卡片下方一行浅色说明里（点击展开详情），不占主列表一行；未配对 `_pre` 显示「未完成操作 · 写前回滚点」标签。
- **手动快照行**：主按钮同样是带文字的「恢复」（若当前值等于该行**原始字节**，则按钮旁直接写灰色小字「当前正在使用」而非只摆一个 0.3 透明度的图标；若因值类型损坏不可恢复，显示「不可恢复」标签并在行内给出原因）。
- **校验标识收敛**：全部通过时不给每行挂绿框胶囊，改为行首一枚小勾或省略，仅异常记录显示红色「校验失败·不可恢复」；`registry64 · 1` 改为 `64 位视图 · REG_SZ` 并提亮到 `text-slate-400 text-xs`；琥珀横幅文字改 `text-amber-200 text-xs` 提亮。

### 6.5 任务流收敛（减少弹窗打断）
- **随机生成**：删除 `ActionPanel.handleGenerate` 的前置确认框（`ActionPanel.vue:118-130`），点击直接打开预览弹窗；预览弹窗内部直接展示「当前机器码 → 新机器码」对比块 + 描述输入 + 「确认替换（将弹出一次 UAC）」按钮——**不再弹第二个「最终确认」模态框**。
- **自定义替换**：输入弹窗内直接展示旧值/新值对比与「写前会自动保存并校验快照」说明，点「确认替换」后若有需要直接触发 UAC（最多保留一层输入确认弹窗，删掉叠在上面的第二层 ConfirmDialog）。
- **恢复**：点「恢复」→ 一个确认弹窗（清晰对比 `当前值 → 将恢复为`，写明会先保护当前值；`type: 'restore'` 主按钮改蓝色默认变体，去掉 `variant: 'destructive'` 红按钮配蓝图标的冲突，`BackupList.vue:240`）→ 一次 UAC → 结果反馈。
- **反馈分级**：用轻量 toast（2–3 秒自动消失，底部右侧堆叠）承接「已复制」「刷新完成」「备注已保存」「备份已创建」；取消 UAC 用中性 info toast；`rolledBack` 用琥珀色内联提示条（明确“原值未变”）不遮挡页面；只有 `inconsistent` 和需要用户选择的冲突才用模态/常驻卡片。
- **后端预检提前**：弹确认框与弹 UAC 之前，后端先校验目标合法性、非全 0/全 F、与当前原始值不同、无未决恢复锁、备份存在且 HMAC 有效；前端同步预检 `00000000-...`、`FFFFFFFF-...` 和 `equalsCurrent`（`ReplaceModal` 即时提示“与当前机器码相同”并禁用按钮）。

### 6.6 统一弹窗基座（使用已安装的 `radix-vue`，可直接落代码）
本地 `node_modules/radix-vue/dist/Dialog/` 已核实提供 `DialogRoot`（`:open`、`@update:open`）、`DialogPortal`、`DialogOverlay`、`DialogContent`（支持 `@escape-key-down`、`@pointer-down-outside`）、`DialogTitle`、`DialogDescription`、`DialogClose`，自带焦点陷阱、焦点归还、`role="dialog"` 与 `aria-modal`。封装一个 `src/components/ui/BaseDialog.vue` 即可替换 4 份手写弹窗：

```vue
<script setup lang="ts">
import {
  DialogRoot, DialogPortal, DialogOverlay, DialogContent,
  DialogTitle, DialogDescription
} from 'radix-vue';

const props = withDefaults(defineProps<{
  open: boolean;
  title: string;
  busy?: boolean;
  maxWidthClass?: string;
}>(), { busy: false, maxWidthClass: 'max-w-lg' });

const emit = defineEmits<{ 'update:open': [value: boolean] }>();

function onOpenChange(value: boolean) {
  // 写入/UAC 进行中禁止通过 Esc 或外部交互关闭；业务层也可保留此守卫
  if (!value && props.busy) return;
  emit('update:open', value);
}
function guardOutside(event: Event) {
  if (props.busy) event.preventDefault();
}
</script>

<template>
  <DialogRoot :open="props.open" :modal="true" @update:open="onOpenChange">
    <DialogPortal>
      <DialogOverlay class="fixed inset-0 z-50 bg-black/60 backdrop-blur-sm overflow-y-auto" />
      <DialogContent
        class="fixed left-1/2 top-1/2 z-50 -translate-x-1/2 -translate-y-1/2 w-[calc(100vw-2rem)] max-h-[calc(100dvh-2rem)] flex flex-col bg-slate-800 border border-slate-600 rounded-2xl shadow-2xl focus:outline-none"
        :class="props.maxWidthClass"
        @escape-key-down="guardOutside"
        @pointer-down-outside="guardOutside"
      >
        <div class="px-6 pt-5 pb-3 shrink-0">
          <DialogTitle class="text-lg font-semibold text-white">{{ props.title }}</DialogTitle>
          <DialogDescription class="mt-2 text-sm text-slate-300 leading-relaxed whitespace-pre-line break-words">
            <slot name="description" />
          </DialogDescription>
        </div>
        <div class="px-6 overflow-y-auto min-h-0 flex-1"><slot /></div>
        <div class="px-6 py-4 mt-2 border-t border-white/5 flex justify-end gap-3 shrink-0"><slot name="footer" /></div>
      </DialogContent>
    </DialogPortal>
  </DialogRoot>
</template>
```
（注意：上面代码片段省略了外层定位容器滚动场景——`DialogOverlay` 只负责遮罩，`DialogContent` 自身已有 `max-h-[calc(100dvh-2rem)]` + 正文 `overflow-y-auto` + 头尾 `shrink-0`，在 700×500 甚至更小高度下顶部标题和底部按钮都会固定在可视区内。）
- 用 `radix-vue` 后，4 个弹窗的手写 `<Transition>` 与重复 `<style scoped>` 动画（`ConfirmDialog.vue:153-174` 等）全部删除；若后续决定不引入 `radix-vue`，也应把这份基座结构用纯 Vue 实现并卸载未用的 `radix-vue`，不能留两套。
- 如果暂时保留现有 `dialogStore`：至少修 `showConfirm`/`showAlert` 重入时先 `confirmResolver?.(false)` / `alertResolver?.()` 再覆盖（或改为 Promise 队列），删除无人调用的 `setLoading`/`isLoading`，并在 `ConfirmDialog.vue:25`、`AlertDialog.vue:25` 立刻加 `whitespace-pre-line break-words`。

---

## 7. 后端与 IPC 局部重构方案（含可落代码骨架）

### 7.1 构建配置修正（先做，改动极小）
- 将 `src-tauri/Cargo.toml:42-47` 的 `[profile.release]` 移到根 `Cargo.toml`（`src-tauri/Cargo.toml` 中删除整段）：
```toml
# 根 Cargo.toml 末尾
[profile.release]
codegen-units = 1
lto = "thin"
opt-level = "z"
strip = true
# 不设 panic = "abort"：提权助手 panic 时必须有机会写回错误响应，避免父进程干等 120s
```
- `.cargo/config.toml`：删除或收窄 `target-cpu=x86-64-v3`（普通分发版建议不锁 `x86-64-v3`，本机需要性能优化时用环境变量 `RUSTFLAGS` 覆盖）；第 10-11 行改为合法的：
```toml
[source.crates-io]
replace-with = "ustc"
```
并评估是否恢复 `check-revoke = true`（或删除该覆盖）。
- 验收：运行 `cargo build --release` 不再出现 `profiles for the non root package will be ignored` 告警，并在 CI 或本地记录 exe 体积前后对比（当前 11.87 MB）。

### 7.2 恢复状态机重构（解决 §4.1 死锁与报告复活）
目标：**日常写入默认被未决不一致状态锁定，但用户明确授权的一次“恢复指定快照”必须能走通，且能终结 journal。**
1. **区分两类入口**：
   - 普通 `write_machine_guid` / `generate_from_preview` / `restore_backup`：继续拒绝未解决 `Inconsistent`（保持“不盲目覆盖”的安全承诺），但把检查移到 `check_write_access` **之前**（UAC 前预检在 UI 进程先跑一次只读预检命令或本地 `execute` 前判断，避免先弹 UAC）。
   - 新增显式命令 `recover_from_inconsistent(backup_id: String, expected_current_hex: Option<String>) -> Result<TransactionOutcome, CommandError>`（GUI 常驻恢复卡片和 CLI `--restore <id> --force-inconsistent` 明确人工确认后调用；或 CLI 默认增加交互确认提示）：
     - 拿 `lock_operation()` 进程锁；读 `operation.json` 确认存在未决 `Inconsistent`（若没有锁，普通 `restore_backup` 即可）。
     - 校验 `backup_id` 对应记录 HMAC 与 SHA 有效、读取 `record.raw_value()`。
     - **CAS 防并发覆盖**：重读注册表当前 `RawRegistryValue`，若前端传来的 `expected_current_hex` 非空且与当前 `raw_data_hex` 不一致，返回 `SourceChanged` 中止（说明用户看报告期间值又被改了，需重新展示确认）。
     - **现场保护兼容非标准值**：当前不一致的值可能不是合法 REG_SZ GUID（`machine_id.rs:570` `as_guid()` 可为 `None`），而 `BackupRecord::new`（`model.rs:314-316`）遇到非标准 GUID 会报 `UnsupportedOriginal`！因此现场保护不能简单复用 `create_manual_backup`，而应将当前 `value_type + raw_data_hex + sha256` 写入独立的 `rescue-snapshot-<timestamp>.json`（原子写），并在日志记录路径；若值本身是标准 GUID，再额外写一条常规 `PreRestore` 快照。
     - 执行写入目标快照原始字节 → 立即读回确认精确一致（`actual == target`）→ 成功后将 `operation.json` 写为终态 `Committed`（`post_backup_id` 补齐），清理/归档 `recovery-report.json`，返回 `Committed` 结果；失败按既有逻辑回滚到恢复前的实际 `original`，回滚失败保持 `Inconsistent` 并如实返回。
2. **`acknowledgeRecovery` 幂等且不再制造假闭环**：只有终态（`Committed`/`RolledBack`）报告才允许点关闭后 `acknowledge` 删除；未解决 `Inconsistent` 的报告不在主弹窗里一关了之，而是关闭弹窗后仍在主界面顶部/左栏上方显示**常驻恢复卡片**（原值/目标值/当前实际值/写前备份 ID + 复制完整诊断信息 + 「恢复到写前快照」主按钮），不销毁现场信息。

### 7.3 异步命令、防假死与助手进程通信
所有触碰注册表、磁盘、UAC 等待的命令改为 `async fn` + `tauri::async_runtime::spawn_blocking`（Context7 已核实 async command 经 `respond_async_serialized` 投到 `crate::async_runtime` 执行，脱离 WebView 主线程）。以写命令为例：
```rust
#[tauri::command]
async fn write_machine_guid_command(
    new_guid: String,
    description: Option<String>,
) -> Result<TransactionOutcome, CommandError> {
    tauri::async_runtime::spawn_blocking(move || {
        service()
            .and_then(|app| app.write_machine_guid(&new_guid, description))
            .map_err(CommandError::from)
    })
    .await
    .map_err(|err| CommandError::internal(format!("后台任务异常结束: {err}")))?
}
```
（注：本地 Tauri `2.9.5` 的 `ipc/mod.rs:240` 已有 `impl<T: Serialize> From<T> for InvokeError`，因此 `Result<T, CommandError>` 中的 `CommandError: Serialize` 会自动序列化为对象 reject 给前端，前端 `catch` 拿到的就是 `{ code, message, status, currentGuid }` 对象，不再只是字符串。）

助手通信加固（`helper.rs`）：
- **`handle_request` 全路径兜底响应**：拆成两段——先尽力加载可信 `IntegrityKey`（仅当 key 可读且 `request_path` 位于该 `data_dir/helper-requests/` 下时，才为失败写**已签名**的 `HelperResponse { success: false, error_code: Some("helperProtocol"), error: Some(err.user_message()), ... }`）；如果连可信 key 都无法加载，写一个带 `preVerificationFailure: true` 的最小标记 JSON 让父进程**立即返回**「提权助手启动校验失败，未执行任何写入」（父进程只把它当作“确定未执行”的快速失败信号，绝不当作已执行结果）。原则：任何未通过验签的请求绝不执行写操作。
- **监控子进程退出，替代盲轮询 120s**：Windows 下把 `ShellExecuteW` 换成 `ShellExecuteExW`（`SEE_MASK_NOCLOSEPROCESS`），拿到 `hProcess` 后在 `spawn_blocking` 中循环同时检查响应文件、`WaitForSingleObject(hProcess, 0)`（或轮询间隔 100ms 非阻塞检查）和截止时间——助手一旦提前退出且没有响应文件，立刻读取退出码并返回失败，不再干等 120 秒。
- **超时取消协议**：超时时不简单删 `request_path` 让后到的 UAC 点击执行孤儿请求，而是写入一个 `request_id.cancel` 取消标记（助手读取请求时先检查取消标记，存在则拒绝执行并写响应）；UAC 交互总时限建议缩短到 90–120s 并在 UI 显示“正在等待管理员授权（剩余 N 秒）”，允许用户主动点击「取消等待」。

### 7.4 结构化错误与助手业务错误码透传
- 新增 `CommandError`（放在 `model.rs`）：
```rust
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CommandError {
    pub code: String,                 // 直接复用 BackupError::kind()，例如 elevationCancelled / sourceChanged / targetSameAsCurrent
    pub message: String,              // 脱敏后的 user_message，可直接展示给用户
    pub status: Option<TransactionStatus>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub current_guid: Option<String>,
}

impl From<BackupError> for CommandError {
    fn from(error: BackupError) -> Self {
        Self { code: error.kind().to_string(), message: error.user_message(), status: None, current_guid: None }
    }
}
```
（`CommandError` 同时可 `impl From<CommandError> for String` 兼容尚未迁移的命令，或一次性把 16 个命令统一迁完，推荐一次迁完以免两套错误形状并存。）
- `HelperResponse` 增加 `#[serde(default)] pub error_code: Option<String>`，`process_request` 的 `Err(error)` 分支写入 `error_code: Some(error.kind().into())`、`error: Some(error.user_message())`；父进程收到 `error_code` 时**直接返回对应业务 code 与原始 message 的 `CommandError`**，不再包成 `BackupError::HelperProtocol`。`ElevationCancelled` 前端按 `code === 'elevationCancelled'` 展示 info toast 而不是错误弹窗。
- 前端 `types/index.ts` 与 `src/api/` 增加统一 `parseInvokeError(err: unknown): CommandError`：兼容字符串（过渡期）与对象，store 只消费 `AppError` 类型。

### 7.5 原始字节比较、预览生命周期与 UAC 前预检
- **精确原始值比较**：`machine_id.rs:126` 的 `equals_current` 改为比较 `RawRegistryValue`（`record.value_type == current.value_type && record.raw_data_hex.eq_ignore_ascii_case(&current.raw_data_hex)`），`list_backups` 直接传 `Option<&RawRegistryValue>`；`:465` 改为 `if original == target`（`RawRegistryValue` 已 derive `PartialEq/Eq`，`model.rs:126`），大小写/字节不同的快照即可正常恢复。
- **预览后消费**：`consume_preview` 拆为 `peek_preview(&self, preview_id) -> Result<PendingPreview>`（只克隆校验 ID 与 TTL，不 `take`）+ 事务返回 `Committed` 后 `commit_preview(preview_id)` 移除。这样 UAC 取消、源值变化中止、`InsufficientPermissions` 都不会毁掉预览码；只有预览过期（TTL 到期）才必须重生成。前端 `GenerateModal` 仍加一道保险：遇到 `previewExpired`/`previewNotFound` 自动调用 `refreshPreviewGuid()` 并 toast「预览码已自动刷新」，弹窗内显示 5 分钟倒计时。
- **UAC 前轻量预检**：抽出 `preflight(kind, target_or_id)` 方法：检查是否有未决 `Inconsistent`、当前值是否可读且标准 REG_SZ、目标是否合法/非全 0F/非当前值（按原始字节）、目标备份是否存在且 HMAC 有效。`write_machine_guid`/`generate_from_preview`/`restore_backup` 在 `check_write_access`（决定是否弹 UAC）**之前**调用它。注意锁内执行前仍需复查（防 TOCTOU）。

### 7.6 存储层 O(1) 读取、统一排序与 `.bak` 兜底
- `item_for` 改为纯内存函数（不再内部调 `BackupStore::load`），签名接收已加载的备注：
```rust
fn item_for_record(
    &self,
    record: &BackupRecord,
    note: Option<String>,
    current_raw: Option<&RawRegistryValue>,
) -> BackupListItem {
    let verification = self.integrity.verify_record(record);
    let valid = verification.is_ok();
    let equals_current = valid && current_raw
        .map(|cur| record.value_type == cur.value_type && record.raw_data_hex.eq_ignore_ascii_case(&cur.raw_data_hex))
        .unwrap_or(false);
    BackupListItem {
        record: record.clone(),
        description: note,
        valid,
        error: verification.err().map(|e| e.to_string()),
        restorable: valid,
        equals_current,
    }
}
```
- `list_backups` 只加载一次 `store` 和一次 `current_raw`，映射后统一 `sort_by_key`（按 `(timestamp, id)` **倒序**），与前端 `createBackup` 插入顺序一致；前端 `createBackup` 可改为插入后按同一规则排序或直接重拉列表。
- `BackupStore::load` 在主文件 JSON 解析失败时尝试读取同目录 `backups.json.bak`（同样校验 `schema_version`），成功则返回上一代备份并在 `list_backups` 结果附带告警标记提示用户「已从上一代备份副本恢复」，不要静默覆盖主文件。
- `import_bundle` 写入 `store.notes` 前对 note 做 `trim()` + `chars().take(200)`；`ExportResult` 增加 `skipped_invalid_count`（保持 camelCase 序列化），前端提示「已导出 N 条有效备份（另跳过 M 条损坏记录）」；把「记录 ID 冲突」单独映射为 `code = "importConflict"`，不再显示成“文件已损坏”。
- `GLOBAL_SERVICE` 改为 `std::sync::OnceLock<MachineIdService>` + 每次成功初始化才缓存，失败不写入 `OnceLock`（或 `RwLock<Option<MachineIdService>>`），允许磁盘/权限恢复后重试而无需重启进程。

### 7.7 前端 Store、视图模型与类型契约重构
- **拆错误与忙状态**（`src/stores/machineId.ts`）：
  - `readError: ref<string | null>`（仅 `readMachineId` 失败设置，且不清空已有 `currentGuid`），`operationError` 不放进当前值卡渲染分支。
  - `CurrentMachineId.vue` 顺序改为：加载骨架 → `!currentGuid && readError` 错误块 → `currentGuid` 正常块（永远优先展示已知当前值）。
  - `isPermissionLoading` 独立于 `isLoading`；新增跨两个 store 的 `isOperationBusy = computed(() => machineIdStore.operationBusy || backupStore.operationBusy)`，所有写操作、恢复、删除、导入导出、备份按钮统一禁用该状态，防止一边写入一边恢复触发 `OperationBusy`。
- **`ReplaceModal` 立即修复**：`const { isLoading } = storeToRefs(machineIdStore);`（`:144`），并给所有 `close()` 加 `if (isLoading.value) return;`。
- **备注归属**：把用户在替换弹窗输入的内容定义为「本次操作说明」，存在操作分组摘要上；由于 `BackupRecord` 本体有 SHA/HMAC 不能改字段，建议存在 `BackupStore.notes` 的映射扩展（例如 `operation_notes: BTreeMap<String, String>`，key 为 `operation_id`）或在 `list_backups` 返回值上组装分组 DTO；同时把说明也同步写到 `post` 记录（或优先挂 `post` 记录备注），不再只挂在旧码 `pre` 行上。
- **分组视图模型**：在 `src/stores/backup.ts`（或 `src/utils/backupGroups.ts` 纯函数，便于单测）新增 `operationGroups` computed：
  - `key = item.operationId === 'legacy_import' ? item.id : item.operationId`（避免 `legacy_import` 全部并组）。
  - 组内识别 `pre`（`manual`/`preReplace`/`preRestore`）与 `post`（`postReplace`/`postRestore`）配对；缺 `post` 的组标 `incomplete: true` 显示「未完成操作 · 可回滚到写前值」。
  - 默认展示过滤掉独立成行的 `post`（收进组详情），按组内最新 `timestamp` 倒序；同时提供 `全部审计记录` 开关展示未加工的平铺列表。
- **列表排序契约**：把 `tests/fixtures/` 增加一份真实 Rust 序列化的 `list-backups.json`（用 Rust 测试生成并断言），Vitest 和 Playwright mock 都读这份 fixture，避免 mock 与后端排序再次反向。
- **清理死代码**：卸载 `vue-router`、`@vueuse/core`（若 radix-vue 版本内部自带 `@vueuse` 依赖不影响它自带依赖）、`@vitejs/plugin-vue-jsx` 和未用 `tailwindcss-animate`；删除 `tray-icon` feature、未用的 `anyhow` workspace 依赖、占位平台空文件（`windows.rs`/`linux.rs`/`macos.rs` 与 `platform/mod.rs` 对应 mod 声明）、`index.css` 零引用类；`PermissionBadge` 改为 `<button type="button">`，点击结果统一 info 提示；`AppFooter` 删除或实现「帮助文档」「关于」（建议接内置只读说明弹窗，比再装 opener 插件更省事）。
- **同步文档**：改完后同步更新 `README.zh-CN.md` / `README.md` 的 `:23`（手动备份备注）、`:25`（点选记录即可切换）、`:98`（确认框内容）、`:230-232`（inconsistent 恢复路径）与 CLI 说明（`--help` 退出码为 0 但当前 `main.rs:361` 用 `eprintln!` 打到了 stderr，建议 `--help` 正常时改用 `println!`；同时说明 Windows PowerShell 直接交互运行 GUI 程序应使用 `| Out-String` 或 `Start-Process -Wait` 以拿到同步输出）。

---

## 8. pstack-tdd 落地：先写失败测试再改生产代码（回归测试矩阵）

### 本轮已经验证“修复前失败”的证据（临时测试已还原）
| 临时测试名 | 修复前实际结果 | 证明的缺陷 |
| --- | --- | --- |
| `repro_inconsistent_blocks_restore_and_resurrects_after_ack` | FAIL：`ACK后journal仍为Inconsistent，recover_pending再次生成恢复报告` | ack 不终结 journal，报告复活（§4.1） |
| `repro_restore_blocked` | FAIL：`RESTORE_BLOCKED_BY_INCONSISTENT: Some(PendingRecovery("启动恢复：当前值既不是原值也不是目标值，已锁定写入，请人工确认恢复。"))` | 恢复备份在 inconsistent 下被锁死（§4.1） |
| `repro_case_only_raw_difference_cannot_be_restored` | FAIL：`大小写不同但规范化GUID相同，却被标记为equalsCurrent=true从而禁用恢复按钮` | 大小写/原始字节恢复被拦（§4.4） |
| `repro_source_changed_leaves_orphan_pre_backup` | FAIL：`left: 1, right: 0`（SourceChanged 后列表多 1 条 pre） | 中止操作产生孤立可见快照（§5.1） |
| `repro_replace_description_not_on_post_record` | FAIL：`left: None, right: Some("换机备注")` | 备注挂旧值、不挂新值（§5.1） |
| `repro_parent_wraps_business_error_as_generic_helper_protocol` | FAIL：`提权助手业务错误被吞成通用错误: 提权助手未能完成操作，请重试或查看应用日志` | helper 错误泛化（§4.3） |
| `preview_consumed_before_permission_check` | FAIL：`PREVIEW_LOST_ON_FAILED_ATTEMPT: Some(PreviewNotFound)` | 预览在权限检查前消费（§4.5） |

> 诚实说明：本轮用户要的是审查与方案，因此上述测试是在未改生产实现下临时注入验证失败、再原样还原的，**目前仓库测试套件里还没有它们**。实施阶段第一步就是把对应测试正式落盘，确认全红，再逐项改实现转绿。

### 建议正式落地的聚焦回归测试清单
1. Rust（`machine_id.rs` tests，`FakeRegistry` + `TempDir`）：
   - `inconsistent_can_be_recovered_with_explicit_authorization_and_stays_acked`：构造 `Corrupt + Error` → 调 `recover_from_inconsistent(pre_id, expected_current)` 返回 `Committed`，`recover_pending()` 后续返回 `None`，再 `acknowledge_recovery()` 仍不复活，且 `rescue-snapshot-*.json` 存在。
   - `recover_rejects_when_current_changed_since_report`：报告后外部改值 → 带旧 `expected_current_hex` 的恢复返回 `SourceChanged` 且不写注册表。
   - `case_only_difference_restores_exact_bytes`：修复后原测试转绿，断言注册表字节精确等于大写快照。
   - `helper_early_validation_failure_writes_response_and_does_not_execute`：过期请求/目录不受信请求调用 `handle_request` 后父进程能立即读到失败响应且 `FakeRegistry` 未变。
   - `preview_survives_uac_cancel_and_expired_preview_refreshes`：权限拒绝/失败返回后同一 previewId 在 TTL 内仍可重试；过期预览拒绝。
   - `preflight_blocks_invalid_and_same_target_before_elevation`：全 0、全 F、与当前值相同的目标在普通权限（`allow_elevation=true` 模拟路径）下**不进入** `run_elevated_operation`。
   - `list_backups_is_sorted_desc_and_scales_linearly_on_disk_load`：断言列表按时间倒序，并通过注入计数 storage loader（或重构后传入 `&store.notes` 的纯函数单测）证明不再每条记录重读文件。
   - `corrupted_main_store_falls_back_to_bak_with_warning`：写两代后备份后手动损坏 `backups.json`，断言 `load` 从 `.bak` 读出上一代且不丢记录。
2. Vitest（组件/store）：
   - `ReplaceModal` 在 `machineIdStore.isLoading = true` 时禁用确认与关闭，且 `machineIdStore.isLoading` 变化能响应式反映到按钮（直接抓当前非响应式解构 bug——改前必失败）。
   - UAC 取消（reject `{ code: 'elevationCancelled', message: '已取消管理员提权，未执行任何修改' }`）后 `CurrentMachineId` 仍显示当前 GUID，状态栏不显示「发生错误」（抓当前 `v-else-if="error"` bug）。
   - `list_backups` reject 时 `BackupList` 渲染错误告警与「重试加载」，**不渲染**「暂无备份」（抓当前空态误导 bug）。
   - `dialogStore` 重入时前一个 Promise 能 settle（false/被关闭）而不永久挂起。
   - `operationGroups` 分组纯函数：`legacy_import` 每条独立成组、缺 `post` 标未完成、备注不挂错 GUID。
3. Playwright E2E（真实 Vite 页面 + 高保真 fixture mock）：
   - 默认 `900×700` 与最小 `700×500` 视口下，断言「恢复」按钮（按 `getByRole('button', { name: '恢复' })` 而不是靠 `title`）在首屏可见、至少一条可点击，且无横向溢出。
   - 打开替换弹窗按 Tab 循环焦点不逃出弹窗、按 Escape 可关闭（busy 时不可关）、多行 `
` 确认消息 `white-space: pre-line` 生效。

---

## 9. 分阶段实施路线图（顺序、改动范围与验收）

### 阶段 0：P0 安全与可用性止血（先修，不改视觉大框架）
- **范围**：§4.1–§4.7 与 §7.1 构建 profile；额外顺手修 `whitespace-pre-line break-words` 和弹窗 `max-h-[calc(100dvh-2rem)] overflow-y-auto`（可先小改 4 个弹窗样式，后续阶段 2 换基座）。
- **改动文件**：`Cargo.toml`、`src-tauri/Cargo.toml`、`.cargo/config.toml`、`src-tauri/src/{machine_id,helper,main,model,storage,registry,platform/permissions}.rs`、`src/stores/machineId.ts`、`src/components/modals/{ReplaceModal,GenerateModal}.vue`、`src/components/features/{CurrentMachineId,BackupList}.vue`、`src/components/ui/{ConfirmDialog,AlertDialog}.vue`、`src/App.vue`。
- **验收**：§8 对应 Rust 与 Vitest 回归测试先红后绿；全量 `lint/typecheck/test:coverage/cargo test/clippy` 通过；`cargo build --release` 无 profile 忽略告警。

### 阶段 1：任务流与契约局部重构
- **范围**：async command + `CommandError` 契约统一；助手错误码透传与响应兜底；预览后消费；备份 `operationId` 分组视图模型 + `post` 明细收纳 + 备注归属修正；列表 O(N²) 与倒序根治；随机生成去掉前置确认、预览弹窗内一次确认；引入非阻塞 toast 取代成功模态框；前后端目标预检对齐。
- **改动文件**：`src-tauri/src/*`、`src/api/`（新建薄 IPC 封装）、`src/types/index.ts`、`src/stores/{machineId,backup,dialog}.ts`、`src/components/features/{ActionPanel,BackupList}.vue`、`src/components/modals/*`、新增轻量 Toast 组件、测试与 fixture。
- **验收**：随机生成从「3 层前端弹窗 + UAC」收敛为「预览弹窗内 1 次确认 + UAC + toast」；取消 UAC 不污染当前值卡且预览码可重试；默认列表不再平铺重复 `post` 记录，`legacy_import` 不串组；导出显示跳过数。

### 阶段 2：桌面自适应工作台与 UI 基座重塑
- **范围**：按 §6.3 宽屏双栏 / 中屏紧凑单栏落地；`BackupList` 去掉 `max-h-[320px]` 双层滚动改弹性高度；行内「恢复」改带文字主按钮、删除分离标红、徽标与对比度收敛、placeholder 去歧义（改为“粘贴或输入新的 36 位 GUID”，示例只留提示行一处）；用 §6.6 `radix-vue` `BaseDialog` 统一 4 个弹窗并删手写重复 transition；`PermissionBadge` 改 `<button>`；清理页脚假入口、`StatusBar` 冗余卡片、死依赖/死 CSS/占位平台文件；补 `DESIGN.md` 并同步 README/CHANGELOG。
- **验收**：Playwright 截图核对 `900×700`、`1366×768`、`1914×1057` 与 `700×500` 四档——900×700 首屏完整可见 ≥2 条备份及「恢复」按钮，1914 宽不再两侧各空 445px；列表只剩一层滚动；弹窗 700×500 下头尾可见、Esc/Tab/多行显示通过；再走一轮独立视觉评审对比保留项无退化。

### 阶段 3：门禁加固与发布验收
- **范围**：`tsconfig` 把 `tests/**/*.ts`、`e2e/**/*.ts` 纳入类型检查（或 `tsconfig.test.json` 并在 CI 跑 `tsc --noEmit -p tsconfig.test.json`）；测试与 E2E mock 共用 Rust 序列化 fixture；分支覆盖率门槛按实测提升（如先提到 85%，避免 80.96% 贴线）；CI 顶层 `permissions: contents: read` + `create-release` 单独 `contents: write`，`cargo-audit` 预编译/缓存。
- **真机 / 虚拟机验收边界（重要）**：普通单元测试继续 100% 使用 `FakeRegistry`；涉及真实 UAC 取消、真实写入读回、`inconsistent` 注入演练与 `--restore` 恢复演练的测试，**只在一次性 Windows 虚拟机（或明确授权的测试机快照环境）里、显式环境变量开启并带自动恢复原值保护下运行**，不在普通 CI 跑真实 `HKLM` 写入。
- **发布前交付边界声明**：Authenticode 未签名（MSI/NSIS `NotSigned`）等既有事实照实保留在 README/Release 说明。

---

## 10. 已覆盖 / 未验证边界汇总

### 已覆盖（有代码行号、命令输出或实测截图支撑）
- 仓库结构与全部 Rust 源文件（约 3,800 行）、全部 Vue 组件与 Pinia stores、样式、Vitest/Playwright/Rust 测试、CI workflow、打包脚本、Cargo 配置逐项走查。
- 四条图片备注（含黄框四图标区）逐条裁决并对应到代码与浏览器实测指标。
- 7 个 Rust 缺陷复现测试在真实代码上跑出预期失败（后原样还原）；多行折叠、缺失 ARIA、焦点外留、Esc 无效经 Chromium 运行时实测确认。
- 两份独立子代理评审（盲视觉 + UX 任务流）完成并交叉整合。

### 未验证（不得当作已验证结论）
- **未在真机触发真实 UAC 弹窗、未写真实注册表**：`run_elevated_operation` 与 `ShellExecuteW` 的实机行为、UAC 安全桌面焦点切换属代码与官方文档推断，未做现场写入演练。
- **主线程假死的外部表现未录屏计时**：同步命令跑在 Tauri 主线程已由 Context7 源码核实，`helper.rs` 的 120s `thread::sleep` 轮询在主线程执行也已核实；但 WebView2 合成器在阻塞时画面局部是否仍局部重绘、窗口标题是否显示「未响应」未实测录屏。
- **动效、原生 `title` 悬停延迟、Windows DPI 125%/150% 缩放下的像素表现、NVDA/JAWS 读屏朗读**未实测；原生 `title` 在 Chromium 普通按钮的延迟与禁用按钮不触发悬停属浏览器通用行为，仍建议修后实测。
- **多用户 UAC 场景未实测**：标准用户输入管理员凭据提权时，助手以另一个管理员账号运行对 `%LOCALAPPDATA%` 下文件 ACL、DPAPI `CRYPTPROTECT_LOCAL_MACHINE` 解密的影响有代码层面的兼容设计（key 随目录传、LOCAL_MACHINE 解密），但未在本机跨账号实跑。
- **本机安全审计覆盖范围**：`npm audit` 官方源实测 0 high / 4 moderate；`cargo audit` 本轮未在本机执行（本机未确认已装 `cargo-audit`），CI 已配置 `cargo audit` 门禁。
