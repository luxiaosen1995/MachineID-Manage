import { existsSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import type { Page } from '@playwright/test';
import type { BackupItem, RecoveryReport } from '../../src/types';

export const A = '550E8400-E29B-41D4-A716-446655440000';
export const B = '12345678-1234-4234-8234-123456789012';
export const C = '11111111-2222-4333-8444-555555555555';
export const D = '99999999-8888-4777-8666-555555555555';
export const PREVIEW = '9E1A4C6B-12F3-4A7B-8C9D-0E1F2A3B4C5D';

export function makeBackup(overrides: Partial<BackupItem> = {}): BackupItem {
  return {
    id: 'op_pre',
    operationId: 'op',
    guid: A,
    source: 'HKLM\\SOFTWARE\\Microsoft\\Cryptography',
    timestamp: 1700000000,
    reason: 'preReplace',
    registryPath: 'SOFTWARE\\Microsoft\\Cryptography',
    registryView: 'registry64',
    valueType: 1,
    rawDataHex: '00',
    sha256: 'abc123',
    appVersion: '3.1.0',
    valid: true,
    restorable: true,
    equalsCurrent: false,
    ...overrides,
  };
}

function sortDesc(list: BackupItem[]): BackupItem[] {
  return [...list].sort((x, y) => y.timestamp - x.timestamp || (x.id < y.id ? 1 : x.id > y.id ? -1 : 0));
}

/** 后端 list-backups.json 优先，尚未生成时用内联合成快照回退。 */
export function loadListBackupsFixture(): BackupItem[] {
  const p = resolve(process.cwd(), 'tests/fixtures/list-backups.json');
  if (existsSync(p)) {
    try {
      const parsed = JSON.parse(readFileSync(p, 'utf8'));
      if (Array.isArray(parsed) && parsed.length > 0) {
        return sortDesc(parsed as BackupItem[]);
      }
    } catch {
      // fall through to inline fallback
    }
  }
  return sortDesc([
    makeBackup({ id: 'fix_pre_2', operationId: 'fix_op2', guid: A, timestamp: 1700000400 }),
    makeBackup({ id: 'fix_post_2', operationId: 'fix_op2', reason: 'postReplace', guid: B, timestamp: 1700000401 }),
    makeBackup({ id: 'fix_manual', operationId: 'fix_manual', reason: 'manual', guid: D, timestamp: 1700000300, description: '迁移前手动' }),
    makeBackup({ id: 'fix_leg', operationId: 'legacy_import', reason: 'manual', guid: C, timestamp: 1700000100 }),
  ]);
}

export interface MockOptions {
  backups?: BackupItem[];
  hasPermission?: boolean;
  recoveryReport?: RecoveryReport | null;
  listShouldFail?: boolean;
  previewFailInitial?: boolean;
}

export function defaultBackups(): BackupItem[] {
  return sortDesc([
    makeBackup({ id: 'op1_pre', operationId: 'op1', timestamp: 1700002000, guid: A, operationNote: '例行换机操作说明' }),
    makeBackup({ id: 'op1_post', operationId: 'op1', reason: 'postReplace', timestamp: 1700002001, guid: C, operationNote: '例行换机操作说明' }),
    makeBackup({ id: 'm_1', operationId: 'm_1', reason: 'manual', timestamp: 1700001900, guid: B, description: '手动留存点' }),
    makeBackup({ id: 'op2_pre', operationId: 'op2', timestamp: 1700001800, guid: D, reason: 'preRestore' }),
    makeBackup({ id: 'cur_manual', operationId: 'm_cur', reason: 'manual', timestamp: 1700001700, guid: A, equalsCurrent: true }),
    makeBackup({ id: 'leg_1', operationId: 'legacy_import', reason: 'manual', timestamp: 1700001000, guid: D }),
  ]);
}

export async function installIpcMock(page: Page, opts: MockOptions = {}): Promise<void> {
  const initial = {
    currentGuid: A,
    backups: opts.backups || defaultBackups(),
    hasPermission: opts.hasPermission ?? false,
    recoveryReport: opts.recoveryReport || null,
    listShouldFail: opts.listShouldFail ?? false,
    previewFailInitial: opts.previewFailInitial ?? false,
    constants: { A, B, C, PREVIEW },
  };

  await page.addInitScript((cfg) => {
    const state = {
      currentGuid: cfg.currentGuid,
      backups: [...cfg.backups],
      hasPermission: cfg.hasPermission,
      recoveryReport: cfg.recoveryReport,
      listShouldFail: cfg.listShouldFail,
      previewFailInitial: cfg.previewFailInitial,
      previewBehavior: 'ok' as 'ok' | 'expiredOnce',
      writeBehavior: 'ok' as 'ok' | 'cancel',
      generateBehavior: 'ok' as 'ok' | 'cancel',
      lastCopied: '',
      lastBackupDescription: '__unset__' as string | null,
      counts: { preview: 0, ack: 0, recover: 0, restore: 0, generate: 0, write: 0 },
    };

    function sortList() {
      state.backups = [...state.backups].sort(
        (x: any, y: any) => y.timestamp - x.timestamp || (x.id < y.id ? 1 : x.id > y.id ? -1 : 0)
      );
    }

    const okPermission = () => ({
      success: true,
      hasPermission: state.hasPermission,
      method: 'registry_write',
      errorType: null,
      errorMessage: null,
      debugInfo: null,
    });

    const invoke = async (command: string, args?: Record<string, any>) => {
      switch (command) {
        case 'check_permission_command':
          return okPermission();
        case 'read_machine_id':
          return {
            success: true,
            guid: state.currentGuid,
            source: 'HKLM\\SOFTWARE\\Microsoft\\Cryptography',
          };
        case 'get_app_version':
          return '3.1.0';
        case 'get_recovery_status_command':
          return state.recoveryReport;
        case 'acknowledge_recovery_command':
          state.counts.ack += 1;
          state.recoveryReport = null;
          return { success: true };
        case 'list_backups':
          if (state.listShouldFail) {
            throw { code: 'storageFailed', message: 'backups.json 解析失败（mock）' };
          }
          sortList();
          return { success: true, backups: state.backups, count: state.backups.length };
        case 'backup_machine_guid': {
          state.lastBackupDescription = args?.description ?? null;
          const b = {
            id: 'manual_new_' + state.counts.restore + '_' + state.backups.length,
            operationId: 'manual_new_' + state.backups.length + '_' + Date.now(),
            guid: state.currentGuid,
            source: 'HKLM\\SOFTWARE\\Microsoft\\Cryptography',
            timestamp: 1700010000 + state.backups.length,
            reason: 'manual' as const,
            registryPath: 'SOFTWARE\\Microsoft\\Cryptography',
            registryView: 'registry64',
            valueType: 1,
            rawDataHex: '00',
            sha256: 'newsha',
            appVersion: '3.1.0',
            description: args?.description || undefined,
            valid: true,
            restorable: true,
            equalsCurrent: true,
          };
          state.backups = [b, ...state.backups];
          sortList();
          return { success: true, backup: b };
        }
        case 'preview_random_guid_command': {
          state.counts.preview += 1;
          if (state.previewFailInitial && state.counts.preview === 1) {
            throw { code: 'storageFailed', message: 'CSPRNG 预览暂不可用' };
          }
          return {
            success: true,
            previewId: 'preview_id_' + state.counts.preview,
            guid: cfg.constants.PREVIEW,
            expiresAt: Date.now() + 4 * 60 * 1000,
          };
        }
        case 'generate_random_guid_command': {
          state.counts.generate += 1;
          if (state.generateBehavior === 'cancel') {
            state.generateBehavior = 'ok';
            throw { code: 'elevationCancelled', message: '已取消管理员提权，未执行任何修改' };
          }
          if (state.previewBehavior === 'expiredOnce') {
            state.previewBehavior = 'ok';
            throw { code: 'previewExpired', message: '预览已超过有效期' };
          }
          const prev = state.currentGuid;
          const newGuid = cfg.constants.PREVIEW;
          state.currentGuid = newGuid;
          state.backups = [
            ...state.backups.map((x: any) => ({ ...x, equalsCurrent: false })),
            {
              id: 'gen_post_' + state.counts.generate,
              operationId: 'gen_op_' + state.counts.generate,
              guid: newGuid,
              source: 'HKLM\\SOFTWARE\\Microsoft\\Cryptography',
              timestamp: 1700020000 + state.counts.generate,
              reason: 'postReplace' as const,
              registryPath: 'SOFTWARE\\Microsoft\\Cryptography',
              registryView: 'registry64',
              valueType: 1,
              rawDataHex: '00',
              sha256: 'g',
              appVersion: '3.1.0',
              valid: true,
              restorable: true,
              equalsCurrent: true,
            },
          ];
          sortList();
          return {
            success: true,
            status: 'committed',
            previousGuid: prev,
            newGuid,
            currentGuid: newGuid,
            warnings: [],
            message: '随机机器码已替换并读回确认',
          };
        }
        case 'write_machine_guid_command': {
          state.counts.write += 1;
          if (state.writeBehavior === 'cancel') {
            state.writeBehavior = 'ok';
            throw { code: 'elevationCancelled', message: '已取消管理员提权' };
          }
          const prev = state.currentGuid;
          const newGuid = String(args?.newGuid || '').toUpperCase();
          state.currentGuid = newGuid;
          state.backups = state.backups.map((x: any) => ({ ...x, equalsCurrent: false }));
          sortList();
          return {
            success: true,
            status: 'committed',
            previousGuid: prev,
            newGuid,
            currentGuid: newGuid,
            warnings: [],
            message: '机器码已成功替换',
          };
        }
        case 'restore_backup_by_id_command': {
          state.counts.restore += 1;
          const target = state.backups.find((x: any) => x.id === args?.id);
          const prev = state.currentGuid;
          if (target) {
            state.currentGuid = target.guid;
            state.backups = state.backups.map((x: any) => ({
              ...x,
              equalsCurrent: x.id === target.id,
            }));
          }
          return {
            success: true,
            status: 'committed',
            previousGuid: prev,
            newGuid: state.currentGuid,
            currentGuid: state.currentGuid,
            warnings: [],
            message: 'MachineGuid 已按原始快照恢复',
          };
        }
        case 'delete_backup_by_id': {
          state.backups = state.backups.filter((x: any) => x.id !== args?.id);
          return { success: true };
        }
        case 'clear_all_backups':
          state.backups = [];
          return { success: true };
        case 'update_backup_description_command': {
          const idx = state.backups.findIndex((x: any) => x.id === args?.id);
          if (idx >= 0) {
            state.backups[idx] = { ...state.backups[idx], description: args?.description || undefined };
            return { success: true, backup: state.backups[idx] };
          }
          throw { code: 'invalidBackup', message: '未找到备份' };
        }
        case 'recover_from_inconsistent_command': {
          state.counts.recover += 1;
          const target = state.backups.find((x: any) => x.id === args?.backupId);
          const targetGuid = target?.guid || state.recoveryReport?.originalGuid || cfg.constants.A;
          state.currentGuid = targetGuid;
          state.recoveryReport = null;
          sortList();
          return {
            success: true,
            status: 'committed',
            previousGuid: targetGuid,
            newGuid: targetGuid,
            currentGuid: targetGuid,
            warnings: [],
            message: '已人工恢复到写前快照',
          };
        }
        case 'export_backups_command':
          return {
            success: true,
            path: args?.path,
            count: 4,
            sha256: 'e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855',
            skippedInvalidCount: 1,
          };
        case 'import_backups_command':
          return { success: true, path: args?.path, imported: 2, skipped: 1 };
        case 'plugin:clipboard-manager|write_text':
          state.lastCopied = String(args?.text || '');
          return undefined;
        case 'plugin:dialog|save':
          return 'C:\\MockExport\\bundle.json';
        case 'plugin:dialog|open':
          return 'C:\\MockExport\\import.json';
        default:
          throw new Error('IPC not mocked in smoke test: ' + command);
      }
    };

    (window as any).__mock = state;
    (window as any).__TAURI_INTERNALS__ = {
      invoke,
      transformCallback: (cb: any) => {
        const id = Math.floor(Math.random() * 1e9);
        (window as any)['_' + id] = cb;
        return id;
      },
      unregisterCallback: (id: number) => {
        delete (window as any)['_' + id];
      },
      convertFileSrc: (path: string) => path,
    };
  }, initial);
}
