import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { flushPromises, mount } from '@vue/test-utils';
import { createPinia, setActivePinia } from 'pinia';
import ActionPanel from '@components/features/ActionPanel.vue';
import { useBackupStore } from '@stores/backup';
import { useDialogStore } from '@stores/dialog';
import { useMachineIdStore } from '@stores/machineId';
import { useToastStore } from '@stores/toast';
import type { BackupItem } from '@types';

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }));
import { invoke } from '@tauri-apps/api/core';
const mockedInvoke = vi.mocked(invoke);

function backup(): BackupItem {
  return {
    id: 'manual_1_pre',
    operationId: 'manual_1',
    guid: '550E8400-E29B-41D4-A716-446655440000',
    source: 'HKLM\\SOFTWARE\\Microsoft\\Cryptography',
    timestamp: 1700000000,
    reason: 'manual',
    registryPath: 'SOFTWARE\\Microsoft\\Cryptography',
    registryView: 'registry64',
    valueType: 1,
    rawDataHex: '00',
    sha256: 'abc',
    appVersion: '3.1.0',
    valid: true,
    restorable: true,
    equalsCurrent: true,
  };
}

describe('ActionPanel actions and global busy', () => {
  beforeEach(() => {
    setActivePinia(createPinia());
    vi.clearAllMocks();
  });
  afterEach(() => {
    vi.restoreAllMocks();
    document.body.innerHTML = '';
  });

  it('renders 3 main buttons and compact permission strip that does not flicker on readLoading', async () => {
    const machine = useMachineIdStore();
    const wrapper = mount(ActionPanel);
    expect(wrapper.findAll('button')).toHaveLength(3);
    expect(wrapper.text()).toContain('普通权限');
    expect(wrapper.text()).toContain('UAC');

    machine.isLoading = true;
    await wrapper.vm.$nextTick();
    expect(wrapper.text()).toContain('普通权限');

    machine.isLoading = false;
    machine.hasPermission = true;
    await wrapper.vm.$nextTick();
    expect(wrapper.text()).toContain('管理员');
  });

  it('manual backup sends undefined note (null over IPC) and shows toast instead of modal', async () => {
    mockedInvoke.mockResolvedValueOnce({ success: true, backup: backup() });
    const dialog = useDialogStore();
    const toast = useToastStore();
    const wrapper = mount(ActionPanel);
    const btn = wrapper.findAll('button').find((b) => b.text().includes('备份机器码'))!;
    await btn.trigger('click');
    await flushPromises();

    expect(mockedInvoke).toHaveBeenCalledWith('backup_machine_guid', { description: null });
    expect(useBackupStore().backups[0].id).toBe('manual_1_pre');
    expect(toast.toasts.some((t) => t.type === 'success')).toBe(true);
    expect(dialog.alertVisible).toBe(false);
  });

  it('manual backup failure reports error; random click opens GenerateModal directly without confirm dialog', async () => {
    mockedInvoke.mockRejectedValueOnce({ code: 'storageFailed', message: '磁盘写入失败' });
    const dialog = useDialogStore();
    const wrapper = mount(ActionPanel);
    await wrapper.findAll('button').find((b) => b.text().includes('备份机器码'))!.trigger('click');
    await flushPromises();
    expect(dialog.alertVisible).toBe(true);
    dialog.closeAlert();

    const confirmSpy = vi.spyOn(dialog, 'showConfirm');
    await wrapper.findAll('button').find((b) => b.text().includes('随机生成'))!.trigger('click');
    await flushPromises();
    expect(confirmSpy).not.toHaveBeenCalled();
    expect(dialog.generateModalVisible).toBe(true);
    expect(dialog.confirmVisible).toBe(false);
  });

  it('disables all 3 action buttons during machine operationBusy or backup loading', async () => {
    const machine = useMachineIdStore();
    const backupStore = useBackupStore();
    const wrapper = mount(ActionPanel);

    machine.operationBusy = true;
    await wrapper.vm.$nextTick();
    expect(wrapper.findAll('button').every((b) => b.attributes('disabled') !== undefined)).toBe(true);

    machine.operationBusy = false;
    backupStore.isLoading = true;
    await wrapper.vm.$nextTick();
    expect(wrapper.findAll('button').every((b) => b.attributes('disabled') !== undefined)).toBe(true);
  });
});
