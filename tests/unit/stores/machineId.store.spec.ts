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
    ...(structuredClone(outcomeFixture) as TransactionOutcome),
    warnings: [],
    ...overrides,
  };
}

describe('MachineId store → Rust transaction contract', () => {
  beforeEach(() => {
    setActivePinia(createPinia());
    vi.clearAllMocks();
  });
  afterEach(() => vi.restoreAllMocks());

  it('reads the current MachineGuid and clears stale state on failure', async () => {
    const store = useMachineIdStore();
    mockedInvoke.mockResolvedValueOnce({ success: true, guid: A, source: 'HKLM\\Cryptography' });
    expect((await store.readMachineId()).success).toBe(true);
    expect(store.currentGuid).toBe(A);

    mockedInvoke.mockRejectedValueOnce(new Error('拒绝访问'));
    expect((await store.readMachineId()).success).toBe(false);
    expect(store.currentGuid).toBe('');
    expect(store.error).toContain('拒绝访问');
  });

  it('parses camelCase permission responses and caches until force refresh', async () => {
    const store = useMachineIdStore();
    mockedInvoke.mockResolvedValue({
      success: true,
      hasPermission: true,
      method: 'registry_write',
      errorType: null,
      errorMessage: null,
      debugInfo: null,
    });
    const first = await store.checkPermission();
    expect(first.data?.hasPermission).toBe(true);
    expect(store.canModify).toBe(true);
    await store.checkPermission();
    expect(mockedInvoke).toHaveBeenCalledTimes(1);
    await store.refreshPermission();
    expect(mockedInvoke).toHaveBeenCalledTimes(2);
  });

  it('uses the exact Rust outcome fixture, not a camelCase mock invented in the test', async () => {
    const store = useMachineIdStore();
    mockedInvoke.mockImplementation(async (command) => {
      if (command === 'write_machine_guid_command') return outcome();
      if (command === 'list_backups') return { success: true, backups: [], count: 0 };
      throw new Error(`unexpected command: ${String(command)}`);
    });

    const result = await store.writeMachineId(B, '测试替换');
    expect(result.success).toBe(true);
    expect(result.status).toBe('committed');
    expect(result.data).toEqual({ previousGuid: A, newGuid: B });
    expect(store.currentGuid).toBe(B);
    expect(mockedInvoke).toHaveBeenCalledWith('write_machine_guid_command', {
      newGuid: B,
      description: '测试替换',
    });
    expect(useBackupStore().loadBackups).toBeDefined();
  });

  it.each([
    ['rolledBack', false, A, '已回滚'],
    ['inconsistent', false, '11111111-2222-4333-8444-555555555555', '状态不一致'],
  ] as const)('reflects %s outcome and authoritative currentGuid', async (status, success, current, message) => {
    const store = useMachineIdStore();
    mockedInvoke.mockResolvedValueOnce(
      outcome({ success, status, currentGuid: current, newGuid: current, message })
    );
    const result = await store.writeMachineId(B);
    expect(result.success).toBe(false);
    expect(result.status).toBe(status);
    expect(store.currentGuid).toBe(current);
    expect(store.error).toBe(message);
  });

  it('keeps the preimage and warning when committed history is pending', async () => {
    const store = useMachineIdStore();
    mockedInvoke.mockImplementation(async (command) => {
      if (command === 'write_machine_guid_command') {
        return outcome({ warnings: ['历史记录暂未补齐，将在下次启动重试'] });
      }
      if (command === 'list_backups') return { success: true, backups: [], count: 0 };
      throw new Error(`unexpected command: ${String(command)}`);
    });
    const result = await store.writeMachineId(B);
    expect(result.success).toBe(true);
    expect(result.warnings).toEqual(['历史记录暂未补齐，将在下次启动重试']);
  });

  it('preview ID is issued by the backend and passed unchanged on confirmation', async () => {
    const store = useMachineIdStore();
    mockedInvoke.mockResolvedValueOnce({
      success: true,
      previewId: 'preview_abc',
      guid: B,
      expiresAt: 1799999999999,
    });
    const preview = await store.previewRandomGuid();
    expect(preview.success).toBe(true);
    expect(preview.data).toEqual({ previewId: 'preview_abc', guid: B, expiresAt: 1799999999999 });

    mockedInvoke.mockImplementation(async (command) => {
      if (command === 'generate_random_guid_command') return outcome();
      if (command === 'list_backups') return { success: true, backups: [], count: 0 };
      throw new Error(`unexpected command: ${String(command)}`);
    });
    const generated = await store.generateRandomMachineId('随机生成', preview.data!.previewId);
    expect(generated.success).toBe(true);
    expect(mockedInvoke).toHaveBeenCalledWith('generate_random_guid_command', {
      description: '随机生成',
      previewId: 'preview_abc',
    });
  });

  it('never falls back to a frontend-generated GUID when preview is missing', async () => {
    const store = useMachineIdStore();
    const result = await store.generateRandomMachineId('没有预览');
    expect(result.success).toBe(false);
    expect(result.error).toContain('缺少后端预览');
    expect(mockedInvoke).not.toHaveBeenCalled();
  });

  it('loads and acknowledges a persisted recovery report', async () => {
    const store = useMachineIdStore();
    const report = {
      operationId: 'op_recovery',
      kind: 'replace' as const,
      status: 'inconsistent' as const,
      wasInterrupted: true,
      originalGuid: A,
      targetGuid: B,
      currentGuid: '11111111-2222-4333-8444-555555555555',
      backupId: 'op_recovery_pre',
      message: '当前值不一致',
      reportedAt: 1,
    };
    mockedInvoke.mockResolvedValueOnce(report).mockResolvedValueOnce({ success: true });
    expect(await store.checkRecovery()).toEqual(report);
    expect(store.recoveryReport?.status).toBe('inconsistent');
    await store.acknowledgeRecovery();
    expect(store.recoveryReport).toBeNull();
    expect(mockedInvoke).toHaveBeenLastCalledWith('acknowledge_recovery_command');
  });

  it('does not fabricate a stale hard-coded version when backend fails', async () => {
    const store = useMachineIdStore();
    mockedInvoke.mockRejectedValueOnce(new Error('IPC down'));
    expect(await store.getAppVersion()).toBe('未知');
    expect(store.appVersion).toBe('未知');
  });

  it('surfaces IPC errors for every write/preview/restart path', async () => {
    const store = useMachineIdStore();
    mockedInvoke.mockRejectedValue(new Error('IPC down'));
    expect((await store.checkPermission(true)).success).toBe(false);
    expect(store.hasPermission).toBe(false);
    expect((await store.writeMachineId(B)).success).toBe(false);
    expect((await store.previewRandomGuid()).success).toBe(false);
    expect((await store.generateRandomMachineId('x', 'preview_1')).success).toBe(false);
    expect((await store.restartAsAdmin()).success).toBe(false);
    store.currentGuid = B;
    vi.mocked(writeText).mockRejectedValueOnce(new Error('剪贴板不可用'));
    expect(await store.copyToClipboard()).toBe(false);
  });
});
