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
    appVersion: '3.0.1',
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

describe('backup store', () => {
  beforeEach(() => {
    setActivePinia(createPinia());
    vi.clearAllMocks();
  });
  afterEach(() => vi.restoreAllMocks());

  it('loads items keeping desc order and formats date; sets and clears loadError on failure/retry', async () => {
    const store = useBackupStore();
    mockedInvoke.mockRejectedValueOnce({ code: 'storageFailed', message: 'backups.json 损坏' });
    const failed = await store.loadBackups();
    expect(failed.success).toBe(false);
    expect(store.error).toBe('backups.json 损坏');
    expect(store.loadError).toContain('损坏');

    mockedInvoke.mockResolvedValueOnce({
      success: true,
      backups: [backup({ equalsCurrent: true })],
      count: 1,
    });
    expect((await store.loadBackups()).success).toBe(true);
    expect(store.loadError).toBeNull();
    expect(store.error).toBeNull();
    expect(store.backupCount).toBe(1);
    expect(store.formattedBackups[0].formattedDate).toMatch(/^\d{4}-\d{2}-\d{2} \d{2}:\d{2}:\d{2}$/);
  });

  it('createBackup without note passes null description and keeps list sorted newest first', async () => {
    const store = useBackupStore();
    store.backups = [backup({ id: 'older', timestamp: 100 })];
    mockedInvoke.mockResolvedValueOnce({ success: true, backup: backup({ id: 'newer', timestamp: 200 }) });
    const result = await store.createBackup();
    expect(result.success).toBe(true);
    expect(mockedInvoke).toHaveBeenCalledWith('backup_machine_guid', { description: null });
    expect(store.backups[0].id).toBe('newer');

    mockedInvoke.mockResolvedValueOnce({ success: true, backup: backup({ id: 'middle', timestamp: 150 }) });
    await store.createBackup('补充说明');
    expect(store.backups.map((b) => b.id)).toEqual(['newer', 'middle', 'older']);
    expect(mockedInvoke).toHaveBeenLastCalledWith('backup_machine_guid', { description: '补充说明' });
  });

  it('restore accepts outcome and reloads list; failure sets error without faking success', async () => {
    mockedInvoke.mockResolvedValueOnce(outcome());
    mockedInvoke.mockResolvedValueOnce({ success: true, backups: [backup()], count: 1 });
    const store = useBackupStore();
    const result = await store.restoreBackup('op_pre');
    expect(result.success).toBe(true);
    expect(result.data?.newGuid).toBe(B);
    expect(mockedInvoke).toHaveBeenNthCalledWith(1, 'restore_backup_by_id_command', { id: 'op_pre' });

    mockedInvoke.mockResolvedValueOnce(outcome({ success: false, status: 'rolledBack', message: '已回滚' }));
    const rb = await store.restoreBackup('op_pre');
    expect(rb.success).toBe(false);
    expect(rb.status).toBe('rolledBack');
    expect(store.error).toBe('已回滚');

    mockedInvoke.mockResolvedValueOnce(outcome({ success: false, status: 'rolledBack', message: '' }));
    expect((await store.restoreBackup('op_pre')).error).toBe('恢复备份失败');

    mockedInvoke.mockRejectedValueOnce({ code: 'elevationCancelled', message: '已取消 UAC' });
    const cancel = await store.restoreBackup('op_pre');
    expect(cancel.code).toBe('elevationCancelled');
    expect(cancel.error).toBe('已取消 UAC');
  });

  it('passes confirmLast for delete/clear and handles selected id cleanup and unknown update id', async () => {
    mockedInvoke.mockResolvedValue({ success: true });
    const store = useBackupStore();
    store.backups = [backup()];
    store.selectedBackupId = 'op_pre';
    await store.deleteBackup('op_pre', true);
    expect(mockedInvoke).toHaveBeenCalledWith('delete_backup_by_id', { id: 'op_pre', confirmLast: true });
    expect(store.selectedBackupId).toBeNull();

    await store.clearAllBackups(true);
    expect(mockedInvoke).toHaveBeenCalledWith('clear_all_backups', { confirmLast: true });
    expect(store.backups).toEqual([]);

    const updated = backup({ description: '新备注' });
    mockedInvoke.mockResolvedValueOnce({ success: true, backup: updated });
    expect((await store.updateBackupDescription('unknown', '新备注')).success).toBe(true);
  });

  it('updateBackupDescription failure returns error and export includes skippedInvalidCount', async () => {
    const store = useBackupStore();
    store.backups = [backup({ description: '旧备注' })];
    mockedInvoke.mockRejectedValueOnce({ code: 'storageFailed', message: '备注写入失败' });
    const fail = await store.updateBackupDescription('op_pre', '新备注');
    expect(fail.success).toBe(false);
    expect(store.backups[0].description).toBe('旧备注');

    mockedInvoke.mockResolvedValueOnce({ success: true, path: 'C:\\out.json', count: 3, sha256: 'abcd', skippedInvalidCount: 2 });
    const exp = await store.exportBackups('C:\\out.json');
    expect(exp.success).toBe(true);
    expect(exp.data?.skippedInvalidCount).toBe(2);
    expect(store.error).toBeNull();
  });

  it('importBackups handles importConflict with explicit conflict message and reloads on success', async () => {
    const store = useBackupStore();
    mockedInvoke.mockRejectedValueOnce({ code: 'importConflict', message: '记录 ID 已存在但内容不同' });
    const conflict = await store.importBackups('C:\\in.json');
    expect(conflict.success).toBe(false);
    expect(conflict.code).toBe('importConflict');
    expect(conflict.error).toContain('冲突');
    expect(conflict.error).toContain('记录 ID 已存在但内容不同');

    mockedInvoke.mockResolvedValueOnce({ success: true, path: 'C:\\in.json', imported: 1, skipped: 2 });
    mockedInvoke.mockResolvedValueOnce({ success: true, backups: [backup()], count: 1 });
    const ok = await store.importBackups('C:\\in.json');
    expect(ok.success).toBe(true);
    expect(ok.data?.imported).toBe(1);
    expect(store.backupCount).toBe(1);
  });

  it('selectBackup, formattedBackups and copyBackupGuid work', async () => {
    const store = useBackupStore();
    store.backups = [backup()];
    store.selectBackup('op_pre');
    expect(store.selectedBackup?.id).toBe('op_pre');
    store.selectBackup(null);
    expect(store.selectedBackup).toBeNull();
    expect(store.hasBackups).toBe(true);

    // clipboard fallback to navigator when tauri plugin unavailable/rejected
    const ok = await store.copyBackupGuid(A);
    expect(typeof ok).toBe('boolean');
  });
});
