import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { createPinia, setActivePinia } from 'pinia';
import { useBackupStore } from '@stores/backup';
import { useMachineIdStore } from '@stores/machineId';
import type { BackupItem, TransactionOutcome } from '@types';

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }));
vi.mock('@tauri-apps/plugin-clipboard-manager', () => ({ writeText: vi.fn() }));
import { invoke } from '@tauri-apps/api/core';
const mockedInvoke = vi.mocked(invoke);

const A = '550E8400-E29B-41D4-A716-446655440000';
const B = '12345678-1234-4234-8234-123456789012';

function item(overrides: Partial<BackupItem> = {}): BackupItem {
  return {
    id: 'op_pre',
    operationId: 'op',
    guid: A,
    source: 'src',
    timestamp: 10,
    reason: 'preReplace',
    registryPath: 'SOFTWARE\\Cryptography',
    registryView: 'registry64',
    valueType: 1,
    rawDataHex: '00',
    sha256: 's',
    appVersion: '3.1',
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
    warnings: [],
    message: 'ok',
    ...overrides,
  };
}

describe('store fallback and warning edge branches', () => {
  beforeEach(() => {
    setActivePinia(createPinia());
    vi.clearAllMocks();
  });
  afterEach(() => vi.restoreAllMocks());

  it('backup store handles undefined backups array, missing selected ids and empty error messages', async () => {
    const store = useBackupStore();
    store.backups = [item()];
    expect(store.hasBackups).toBe(true);
    store.backups = [];
    store.selectedBackupId = 'keep-me';
    mockedInvoke.mockResolvedValueOnce({ success: true, backups: [], count: 0 });
    await store.loadBackups();
    expect(store.selectedBackupId).toBeNull();

    mockedInvoke.mockResolvedValueOnce({ success: true });
    await store.loadBackups();
    expect(store.backups).toEqual([]);

    mockedInvoke.mockRejectedValueOnce({});
    const c1 = await store.createBackup('   ');
    expect(c1.error).toBe('备份失败');
    expect(mockedInvoke).toHaveBeenLastCalledWith('backup_machine_guid', { description: null });

    mockedInvoke.mockRejectedValueOnce('');
    expect((await store.deleteBackup('missing')).error).toBe('删除备份失败');

    mockedInvoke.mockRejectedValueOnce(new Error(''));
    expect((await store.clearAllBackups()).error).toBe('清空备份失败');

    mockedInvoke.mockRejectedValueOnce({});
    expect((await store.updateBackupDescription('x', '')).error).toBe('更新备份描述失败');
    expect(mockedInvoke).toHaveBeenLastCalledWith('update_backup_description_command', { id: 'x', description: null });

    mockedInvoke.mockRejectedValueOnce({});
    expect((await store.exportBackups('C:\\o.json')).error).toBe('导出备份失败');

    mockedInvoke.mockRejectedValueOnce({ code: 'importConflict', message: '' });
    expect((await store.importBackups('C:\\i.json')).error).toContain('导入记录冲突');

    mockedInvoke.mockRejectedValueOnce({ code: 'other' });
    expect((await store.importBackups('C:\\i.json')).error).toBe('导入备份失败');
  });

  it('restoreBackup handles missing warnings, failed list reload and empty fallback strings', async () => {
    const store = useBackupStore();
    mockedInvoke
      .mockResolvedValueOnce(outcome({ warnings: undefined as unknown as string[], message: '' }))
      .mockRejectedValueOnce(new Error('list_backups 拉取失败'));
    const r1 = await store.restoreBackup('op_pre');
    expect(r1.success).toBe(true);
    expect(r1.warnings?.some((w) => w.includes('刷新备份列表失败'))).toBe(true);

    mockedInvoke.mockResolvedValueOnce(outcome({ warnings: ['w1'], message: '恢复ok' }));
    mockedInvoke.mockRejectedValueOnce('拉取失败');
    const r2 = await store.restoreBackup('op_pre');
    expect(r2.success).toBe(true);
    expect(r2.warnings).toContain('w1');

    mockedInvoke.mockResolvedValueOnce(outcome({ success: false, status: 'rolledBack', message: '' }));
    expect((await store.restoreBackup('op_pre')).error).toBe('恢复备份失败');

    mockedInvoke.mockRejectedValueOnce({ code: 'pendingRecovery', status: 'inconsistent', message: '锁死' });
    const r3 = await store.restoreBackup('op_pre');
    expect(r3.code).toBe('pendingRecovery');
    expect(r3.status).toBe('inconsistent');
  });

  it('machineId store read/checkPermission fallbacks and empty-string messages', async () => {
    const store = useMachineIdStore();
    mockedInvoke.mockRejectedValueOnce('');
    expect((await store.readMachineId()).error).toBe('读取机器码失败');

    mockedInvoke.mockResolvedValueOnce({ success: false, hasPermission: true, method: '' });
    const p = await store.checkPermission(true);
    expect(p.success).toBe(false);
    expect(store.permissionMethod).toBe('unknown');
    expect(p.data?.method).toBe('unknown');

    mockedInvoke.mockResolvedValueOnce({ success: true, hasPermission: false, method: '' });
    await store.checkPermission(true);
    expect(store.permissionMethod).toBe('unknown');

    mockedInvoke.mockRejectedValueOnce({ code: 'x', message: '' });
    expect((await store.checkPermission(true)).error).toBe('权限检查失败');
  });

  it('machineId acceptTransaction handles missing warnings, failed loadBackups and throwing loadBackups', async () => {
    const store = useMachineIdStore();
    const backupStore = useBackupStore();

    mockedInvoke.mockResolvedValueOnce(outcome({ currentGuid: null, warnings: undefined as unknown as string[] }));
    vi.spyOn(backupStore, 'loadBackups').mockResolvedValueOnce({ success: false, error: '磁盘忙' });
    const r1 = await store.writeMachineId(B, '  带空格  ');
    expect(r1.success).toBe(true);
    expect(store.currentGuid).toBe(B);
    expect(r1.warnings?.some((w) => w.includes('磁盘忙'))).toBe(true);
    expect(mockedInvoke).toHaveBeenCalledWith('write_machine_guid_command', { newGuid: B, description: '带空格' });

    mockedInvoke.mockResolvedValueOnce(outcome({ warnings: undefined as unknown as string[] }));
    vi.spyOn(backupStore, 'loadBackups').mockRejectedValueOnce({ message: '离线' });
    const r2 = await store.writeMachineId(B);
    expect(r2.success).toBe(true);
    expect(r2.warnings?.length).toBeGreaterThan(0);

    mockedInvoke.mockResolvedValueOnce(outcome({ success: false, status: 'rolledBack', message: '' }));
    const r3 = await store.generateRandomMachineId(undefined, 'pv1');
    expect(r3.success).toBe(false);
    expect(r3.error).toBe('机器码操作未完成');
  });

  it('generateRandomMachineId / recoverFromInconsistent / misc methods cover guard and catch branches', async () => {
    const store = useMachineIdStore();
    store.operationBusy = true;
    expect((await store.generateRandomMachineId('d', 'p')).code).toBe('operationBusy');
    expect((await store.recoverFromInconsistent('b1')).code).toBe('operationBusy');
    store.operationBusy = false;

    mockedInvoke.mockRejectedValueOnce({});
    expect((await store.generateRandomMachineId('d', 'p')).error).toBe('生成机器码失败');

    mockedInvoke.mockImplementationOnce(async () => outcome({ success: true, currentGuid: B, message: 'gen ok' }) as never);
    mockedInvoke.mockImplementationOnce(async () => ({ success: true, backups: [], count: 0 }) as never);
    const genOk = await store.generateRandomMachineId(undefined, 'p_ok');
    expect(genOk.success).toBe(true);

    mockedInvoke.mockRejectedValueOnce({});
    expect((await store.previewRandomGuid()).error).toBe('生成预览 GUID 失败');

    mockedInvoke.mockRejectedValueOnce({});
    expect((await store.recoverFromInconsistent('b1')).error).toBe('人工恢复失败');

    // recoverFromInconsistent returns unsuccessful outcome (Ok shape failure)
    mockedInvoke.mockImplementationOnce(async () => outcome({ success: false, status: 'rolledBack', message: '救援回滚' }) as never);
    const recRb = await store.recoverFromInconsistent('b1', undefined);
    expect(recRb.success).toBe(false);
    expect(store.recoveryReport).toBeNull();

    mockedInvoke.mockRejectedValueOnce({});
    expect(await store.checkRecovery()).toBeNull();
    mockedInvoke.mockRejectedValueOnce({});
    expect(await store.acknowledgeRecovery()).toBe(false);

    mockedInvoke.mockResolvedValueOnce('3.2.0');
    expect(await store.getAppVersion()).toBe('3.2.0');

    expect(store.isPermissionStale).toBe(true);
    store.lastCheckTime = Date.now();
    expect(store.isPermissionStale).toBe(false);
  });
});
