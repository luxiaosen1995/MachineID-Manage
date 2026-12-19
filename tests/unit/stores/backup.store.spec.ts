import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { createPinia, setActivePinia } from 'pinia';
import { useBackupStore } from '@stores/backup';
import type { BackupItem, TransactionOutcome } from '@types';

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }));
import { invoke } from '@tauri-apps/api/core';
const mockedInvoke = vi.mocked(invoke);

const A = '550E8400-E29B-41D4-A716-446655440000';
const B = '12345678-1234-4234-8234-123456789012';

function backup(overrides: Partial<BackupItem> = {}): BackupItem {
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
    sha256: 'abc',
    appVersion: '2.2.0',
    description: '写入前自动备份',
    valid: true,
    restorable: true,
    equalsCurrent: false,
    ...overrides,
  };
}

function outcome(overrides: Partial<TransactionOutcome> = {}): TransactionOutcome {
  return {
    success: true,
    status: 'committed',
    previousGuid: A,
    newGuid: B,
    currentGuid: B,
    preBackup: backup(),
    postBackup: backup({ id: 'op_post', guid: B, reason: 'postReplace', equalsCurrent: true }),
    warnings: [],
    message: '恢复成功',
    ...overrides,
  };
}

describe('Backup store', () => {
  beforeEach(() => {
    setActivePinia(createPinia());
    vi.clearAllMocks();
  });
  afterEach(() => vi.restoreAllMocks());

  it('loads verified items including valid/restorable/equalsCurrent metadata', async () => {
    mockedInvoke.mockResolvedValueOnce({
      success: true,
      backups: [backup({ equalsCurrent: true })],
      count: 1,
    });
    const store = useBackupStore();
    const result = await store.loadBackups();
    expect(result.success).toBe(true);
    expect(store.backupCount).toBe(1);
    expect(store.backups[0].valid).toBe(true);
    expect(store.backups[0].equalsCurrent).toBe(true);
    // The display timezone depends on the host (local: Asia/Shanghai, CI: UTC);
    // assert the stable format rather than a machine-specific calendar date.
    expect(store.formattedBackups[0].formattedDate).toMatch(
      /^\d{4}-\d{2}-\d{2} \d{2}:\d{2}:\d{2}$/
    );
  });

  it('creates a new snapshot every time and never passes a force flag', async () => {
    mockedInvoke.mockResolvedValueOnce({ success: true, backup: backup() });
    const store = useBackupStore();
    const result = await store.createBackup('手动备份');
    expect(result.success).toBe(true);
    expect(mockedInvoke).toHaveBeenCalledWith('backup_machine_guid', {
      description: '手动备份',
    });
    expect(mockedInvoke.mock.calls[0][1]).not.toHaveProperty('force');
    expect(store.backupCount).toBe(1);
  });

  it('restore accepts real camelCase Rust outcome and reloads list', async () => {
    mockedInvoke.mockResolvedValueOnce(outcome());
    mockedInvoke.mockResolvedValueOnce({ success: true, backups: [], count: 0 });
    const store = useBackupStore();
    const result = await store.restoreBackup('op_pre');
    expect(result.success).toBe(true);
    expect(result.status).toBe('committed');
    expect(result.data?.previousGuid).toBe(A);
    expect(result.data?.newGuid).toBe(B);
    expect(mockedInvoke).toHaveBeenNthCalledWith(1, 'restore_backup_by_id_command', {
      id: 'op_pre',
    });
    expect(mockedInvoke).toHaveBeenNthCalledWith(2, 'list_backups');
  });

  it('restore reports rolledBack/inconsistent without pretending success', async () => {
    mockedInvoke.mockResolvedValueOnce(
      outcome({ success: false, status: 'rolledBack', newGuid: A, currentGuid: A, message: '已回滚' })
    );
    const store = useBackupStore();
    const result = await store.restoreBackup('op_pre');
    expect(result.success).toBe(false);
    expect(result.status).toBe('rolledBack');
    expect(store.error).toBe('已回滚');
    expect(mockedInvoke).toHaveBeenCalledTimes(1);
  });

  it('passes explicit confirmLast for delete and clear', async () => {
    mockedInvoke.mockResolvedValueOnce({ success: true }).mockResolvedValueOnce({ success: true });
    const store = useBackupStore();
    store.backups = [backup({ equalsCurrent: true })];
    await store.deleteBackup('op_pre', true);
    await store.clearAllBackups(true);
    expect(mockedInvoke).toHaveBeenNthCalledWith(1, 'delete_backup_by_id', {
      id: 'op_pre',
      confirmLast: true,
    });
    expect(mockedInvoke).toHaveBeenNthCalledWith(2, 'clear_all_backups', { confirmLast: true });
    expect(store.backups).toEqual([]);
  });

  it('updates note on the returned immutable record', async () => {
    const updated = backup({ description: '新备注' });
    mockedInvoke.mockResolvedValueOnce({ success: true, backup: updated });
    const store = useBackupStore();
    store.backups = [backup({ description: '旧备注' })];
    const result = await store.updateBackupDescription('op_pre', '新备注');
    expect(result.success).toBe(true);
    expect(store.backups[0].description).toBe('新备注');
    expect(mockedInvoke).toHaveBeenCalledWith('update_backup_description_command', {
      id: 'op_pre',
      description: '新备注',
    });
  });

  it('exports and imports via backend paths, then reloads', async () => {
    mockedInvoke
      .mockResolvedValueOnce({
        success: true,
        path: 'C:\\safe\\bundle.json',
        count: 2,
        sha256: 'abcd',
      })
      .mockResolvedValueOnce({
        success: true,
        path: 'C:\\safe\\bundle.json',
        imported: 1,
        skipped: 1,
      })
      .mockResolvedValueOnce({ success: true, backups: [backup()], count: 1 });
    const store = useBackupStore();
    const exported = await store.exportBackups('C:\\safe\\bundle.json');
    expect(exported.success).toBe(true);
    expect(exported.data?.count).toBe(2);
    const imported = await store.importBackups('C:\\safe\\bundle.json');
    expect(imported.success).toBe(true);
    expect(imported.data?.imported).toBe(1);
    expect(store.backupCount).toBe(1);
    expect(mockedInvoke).toHaveBeenCalledWith('export_backups_command', {
      path: 'C:\\safe\\bundle.json',
    });
  });

  it('returns structured failures for every IPC path and never fakes success', async () => {
    const store = useBackupStore();
    mockedInvoke.mockRejectedValue(new Error('IPC down'));
    expect((await store.loadBackups()).success).toBe(false);
    expect((await store.createBackup('x')).success).toBe(false);
    expect((await store.deleteBackup('id', false)).success).toBe(false);
    expect((await store.clearAllBackups(false)).success).toBe(false);
    expect((await store.updateBackupDescription('id', 'x')).success).toBe(false);
    expect((await store.restoreBackup('id')).success).toBe(false);
    expect((await store.exportBackups('C:\\out.json')).success).toBe(false);
    expect((await store.importBackups('C:\\in.json')).success).toBe(false);
    expect(store.error).toContain('IPC down');
    expect(store.backups).toEqual([]);
  });

  it('normalizes non-Error failures and clears a selected id that disappeared', async () => {
    const store = useBackupStore();
    store.selectedBackupId = 'missing';
    mockedInvoke.mockResolvedValueOnce({ success: true, backups: [], count: 0 });
    await store.loadBackups();
    expect(store.selectedBackupId).toBeNull();

    mockedInvoke.mockRejectedValueOnce('字符串错误');
    expect((await store.createBackup()).error).toBe('字符串错误');
    mockedInvoke.mockRejectedValueOnce(undefined);
    expect((await store.createBackup('没有详情')).success).toBe(false);
    expect(store.error).toBeTruthy();
  });

  it('delete clears the selected item and update tolerates an unknown id', async () => {
    const store = useBackupStore();
    store.backups = [backup()];
    store.selectedBackupId = 'op_pre';
    mockedInvoke.mockResolvedValueOnce({ success: true });
    await store.deleteBackup('op_pre');
    expect(store.selectedBackupId).toBeNull();
    expect(store.backups).toEqual([]);

    const updated = backup({ description: '新' });
    mockedInvoke.mockResolvedValueOnce({ success: true, backup: updated });
    const result = await store.updateBackupDescription('unknown', '新');
    expect(result.success).toBe(true);
    expect(store.backups).toEqual([]);
  });

  it('restore failure with empty message uses a safe fallback', async () => {
    mockedInvoke.mockResolvedValueOnce({
      success: false,
      status: 'rolledBack',
      message: '',
      warnings: [],
    });
    const store = useBackupStore();
    const result = await store.restoreBackup('op_pre');
    expect(result.success).toBe(false);
    expect(store.error).toBe('恢复备份失败');
  });
});
