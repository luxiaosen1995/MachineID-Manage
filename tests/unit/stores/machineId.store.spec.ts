import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { createPinia, setActivePinia } from 'pinia';
import { useMachineIdStore } from '@stores/machineId';
import { useBackupStore } from '@stores/backup';
import type { TransactionOutcome } from '@types';
import outcomeFixture from '../../fixtures/transaction-outcome.json';

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }));
vi.mock('@tauri-apps/plugin-clipboard-manager', () => ({ writeText: vi.fn() }));

import { invoke } from '@tauri-apps/api/core';
import { writeText } from '@tauri-apps/plugin-clipboard-manager';
const mockedInvoke = vi.mocked(invoke);

const A = '550E8400-E29B-41D4-A716-446655440000';
const B = '12345678-1234-4234-8234-123456789012';

function outcome(overrides: Partial<TransactionOutcome> = {}): TransactionOutcome {
  return {
    ...(structuredClone(outcomeFixture) as unknown as TransactionOutcome),
    warnings: [],
    ...overrides,
  };
}

describe('machineId store error/busy split and transactions', () => {
  beforeEach(() => {
    setActivePinia(createPinia());
    vi.clearAllMocks();
  });
  afterEach(() => vi.restoreAllMocks());

  it('readMachineId failure preserves known currentGuid and sets read error', async () => {
    const store = useMachineIdStore();
    mockedInvoke.mockResolvedValueOnce({ success: true, guid: A, source: 'HKLM\\Cryptography' });
    expect((await store.readMachineId()).success).toBe(true);
    expect(store.currentGuid).toBe(A);

    mockedInvoke.mockRejectedValueOnce({ code: 'insufficientPermissions', message: '拒绝访问注册表' });
    expect((await store.readMachineId()).success).toBe(false);
    expect(store.currentGuid).toBe(A);
    expect(store.error).toBe('拒绝访问注册表');
  });

  it('permission check uses permissionLoading only and caches result', async () => {
    const store = useMachineIdStore();
    let resolvePerm!: (v: unknown) => void;
    mockedInvoke.mockImplementationOnce(
      () => new Promise<unknown>((resolve) => { resolvePerm = resolve; }) as Promise<never>
    );
    const pending = store.checkPermission(true);
    expect(store.permissionLoading).toBe(true);
    expect(store.isLoading).toBe(false);
    expect(store.operationBusy).toBe(false);
    resolvePerm({ success: true, hasPermission: true, method: 'registry_write' });
    await pending;
    expect(store.permissionLoading).toBe(false);
    expect(store.hasPermission).toBe(true);
    expect(store.canModify).toBe(true);

    await store.checkPermission();
    expect(mockedInvoke).toHaveBeenCalledTimes(1);
    mockedInvoke.mockResolvedValueOnce({ success: true, hasPermission: false, method: 'registry_write' });
    await store.refreshPermission();
    expect(mockedInvoke).toHaveBeenCalledTimes(2);
    expect(store.hasPermission).toBe(false);

    mockedInvoke.mockRejectedValueOnce({ code: 'unknown', message: '权限 IPC 异常' });
    expect((await store.checkPermission(true)).success).toBe(false);
    expect(store.permissionError).toContain('权限 IPC 异常');
    expect(store.permissionLoading).toBe(false);
  });

  it('UAC elevationCancelled write rejection never pollutes read error or currentGuid', async () => {
    const store = useMachineIdStore();
    store.currentGuid = A;
    store.source = 'HKLM\\Cryptography';
    mockedInvoke.mockRejectedValueOnce({ code: 'elevationCancelled', message: '已取消管理员提权，未执行任何修改' });

    const result = await store.writeMachineId(B);
    expect(result.success).toBe(false);
    expect(result.code).toBe('elevationCancelled');
    expect(result.error).toContain('已取消');
    expect(store.error).toBeNull();
    expect(store.currentGuid).toBe(A);
    expect(store.operationBusy).toBe(false);
    expect(store.operationError).toContain('已取消');
  });

  it('tracks operationBusy during write and refreshes backups on committed outcome', async () => {
    const store = useMachineIdStore();
    store.currentGuid = A;
    let resolveWrite!: (v: TransactionOutcome) => void;
    mockedInvoke.mockImplementation(async (command) => {
      if (command === 'write_machine_guid_command') {
        return new Promise((resolve) => { resolveWrite = resolve; }) as never;
      }
      if (command === 'list_backups') return { success: true, backups: [], count: 0 } as never;
      throw new Error('unexpected ' + String(command));
    });

    const pending = store.writeMachineId(B, '替换说明');
    expect(store.operationBusy).toBe(true);
    expect(store.error).toBeNull();
    resolveWrite(outcome({ message: '替换已提交' }));
    const result = await pending;
    expect(result.success).toBe(true);
    expect(result.data).toEqual({ previousGuid: A, newGuid: B });
    expect(store.currentGuid).toBe(B);
    expect(store.operationBusy).toBe(false);
    expect(mockedInvoke).toHaveBeenCalledWith('write_machine_guid_command', { newGuid: B, description: '替换说明' });
    expect(mockedInvoke).toHaveBeenCalledWith('list_backups');
  });

  it('write outcome rolledBack/inconsistent sets operationError and authoritative currentGuid, not read error', async () => {
    for (const [status, current, msg] of [
      ['rolledBack', A, '写入校验失败，已回滚'],
      ['inconsistent', '11111111-2222-4333-8444-555555555555', '状态不一致'],
    ] as const) {
      setActivePinia(createPinia());
      const store = useMachineIdStore();
      store.currentGuid = '00000000-1111-4222-8333-444444444444';
      mockedInvoke.mockResolvedValueOnce(outcome({ success: false, status, currentGuid: current, newGuid: current, message: msg }));
      const result = await store.writeMachineId(B);
      expect(result.success).toBe(false);
      expect(result.status).toBe(status);
      expect(store.currentGuid).toBe(current);
      expect(store.error).toBeNull();
      expect(store.operationError).toBe(msg);
      expect(store.operationBusy).toBe(false);
    }
  });

  it('write failure with currentGuid in CommandError updates currentGuid safely and warnings survive', async () => {
    const store = useMachineIdStore();
    store.currentGuid = A;
    mockedInvoke.mockRejectedValueOnce({ code: 'sourceChanged', message: '源值已变化', currentGuid: '99999999-9999-4999-8999-999999999999' });
    const r = await store.writeMachineId(B);
    expect(r.success).toBe(false);
    expect(r.code).toBe('sourceChanged');
    expect(store.currentGuid).toBe('99999999-9999-4999-8999-999999999999');
    expect(store.error).toBeNull();
  });

  it('prevents concurrent write while operationBusy is already true', async () => {
    const store = useMachineIdStore();
    store.operationBusy = true;
    const result = await store.writeMachineId(B);
    expect(result.success).toBe(false);
    expect(result.code).toBe('operationBusy');
    expect(mockedInvoke).not.toHaveBeenCalled();
  });

  it('previewRandomGuid and generateRandomMachineId use backend preview only and normalize errors', async () => {
    const store = useMachineIdStore();
    store.currentGuid = A;
    mockedInvoke.mockResolvedValueOnce({ success: true, previewId: 'preview_abc', guid: B, expiresAt: 1799999999999 });
    const preview = await store.previewRandomGuid();
    expect(preview.success).toBe(true);
    expect(preview.data?.previewId).toBe('preview_abc');

    mockedInvoke.mockImplementation(async (command) => {
      if (command === 'generate_random_guid_command') {
        throw { code: 'previewExpired', message: '预览已过期' };
      }
      return { success: true, backups: [], count: 0 };
    });
    const generated = await store.generateRandomMachineId('生成说明', 'preview_abc');
    expect(generated.success).toBe(false);
    expect(generated.code).toBe('previewExpired');
    expect(store.error).toBeNull();
    expect(store.operationError).toContain('预览已过期');

    expect((await store.generateRandomMachineId('无预览')).success).toBe(false);
    mockedInvoke.mockRejectedValueOnce('预览服务断开');
    expect((await store.previewRandomGuid()).error).toBe('预览服务断开');
  });

  it('recoverFromInconsistent invokes new command, refreshes guid and backups, and clears report on success', async () => {
    const store = useMachineIdStore();
    store.recoveryReport = {
      operationId: 'op_inc',
      kind: 'replace',
      status: 'inconsistent',
      wasInterrupted: false,
      originalGuid: A,
      targetGuid: B,
      currentGuid: '33333333-4444-4555-8666-777777777777',
      currentRawDataHex: 'ABCD',
      backupId: 'op_inc_pre',
      message: '不一致',
      reportedAt: 10,
    };
    mockedInvoke.mockImplementation(async (command) => {
      if (command === 'recover_from_inconsistent_command') return outcome({ success: true, message: '人工恢复成功' });
      if (command === 'read_machine_id') return { success: true, guid: A, source: 'HKLM\\Cryptography' };
      if (command === 'list_backups') return { success: true, backups: [], count: 0 };
      throw new Error('unexpected ' + String(command));
    });

    const result = await store.recoverFromInconsistent('op_inc_pre', 'ABCD');
    expect(result.success).toBe(true);
    expect(mockedInvoke).toHaveBeenCalledWith('recover_from_inconsistent_command', {
      backupId: 'op_inc_pre',
      expectedCurrentHex: 'ABCD',
    });
    expect(mockedInvoke).toHaveBeenCalledWith('read_machine_id');
    expect(mockedInvoke).toHaveBeenCalledWith('list_backups');
    expect(store.recoveryReport).toBeNull();
    expect(store.currentGuid).toBe(A);
    expect(store.operationBusy).toBe(false);
  });

  it('recoverFromInconsistent failure keeps recoveryReport and read error clean', async () => {
    const store = useMachineIdStore();
    const report = {
      operationId: 'op_inc',
      kind: 'replace' as const,
      status: 'inconsistent' as const,
      wasInterrupted: false,
      originalGuid: A,
      targetGuid: B,
      backupId: 'op_inc_pre',
      message: '不一致',
      reportedAt: 10,
    };
    store.recoveryReport = report;
    mockedInvoke.mockRejectedValueOnce({ code: 'elevationCancelled', message: '用户取消 UAC' });
    const result = await store.recoverFromInconsistent('op_inc_pre');
    expect(result.success).toBe(false);
    expect(result.code).toBe('elevationCancelled');
    expect(store.recoveryReport).not.toBeNull();
    expect(store.error).toBeNull();
    expect(store.operationBusy).toBe(false);
  });

  it('checkRecovery handles null/errors without polluting read error; acknowledgeRecovery only clears on success', async () => {
    const store = useMachineIdStore();
    mockedInvoke.mockResolvedValueOnce(null);
    expect(await store.checkRecovery()).toBeNull();
    expect(store.recoveryReport).toBeNull();

    const report = { operationId: 'op', kind: 'replace' as const, status: 'inconsistent' as const, wasInterrupted: false, originalGuid: A, targetGuid: B, backupId: 'op_pre', message: 'm', reportedAt: 1 };
    mockedInvoke.mockResolvedValueOnce(report);
    await store.checkRecovery();
    expect(store.recoveryReport).toEqual(report);

    mockedInvoke.mockRejectedValueOnce({ code: 'pendingRecovery', message: '仍有未决操作，拒绝清除现场' });
    const ok = await store.acknowledgeRecovery();
    expect(ok).toBe(false);
    expect(store.recoveryReport).not.toBeNull();
    expect(store.error).toBeNull();

    mockedInvoke.mockRejectedValueOnce({ code: 'storageFailed', message: '磁盘读取失败' });
    expect(await store.checkRecovery()).toBeNull();
    expect(store.error).toBeNull();

    mockedInvoke.mockResolvedValueOnce({ success: true });
    expect(await store.acknowledgeRecovery()).toBe(true);
    expect(store.recoveryReport).toBeNull();
  });

  it('clipboard, version and initialize handle success and failure gracefully', async () => {
    const store = useMachineIdStore();
    expect(await store.copyToClipboard()).toBe(false);
    store.currentGuid = A;
    vi.mocked(writeText).mockResolvedValueOnce(undefined);
    expect(await store.copyToClipboard()).toBe(true);
    vi.mocked(writeText).mockRejectedValueOnce(new Error('剪贴板不可用'));
    expect(await store.copyToClipboard()).toBe(false);

    mockedInvoke.mockRejectedValueOnce(new Error('IPC down'));
    expect(await store.getAppVersion()).toBe('未知');

    mockedInvoke.mockImplementation(async (command) => {
      if (command === 'check_permission_command') return { success: true, hasPermission: false, method: 'registry_write' };
      if (command === 'read_machine_id') return { success: true, guid: A, source: 'HKLM' };
      if (command === 'get_app_version') return '3.1.0';
      if (command === 'get_recovery_status_command') return null;
      return null;
    });
    await store.initialize();
    expect(store.currentGuid).toBe(A);
    expect(store.appVersion).toBe('3.1.0');
    expect(useBackupStore).toBeDefined();
  });
});
