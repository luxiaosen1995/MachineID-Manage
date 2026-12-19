import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { flushPromises, mount } from '@vue/test-utils';
import { createPinia, setActivePinia } from 'pinia';
import ActionPanel from '@components/features/ActionPanel.vue';
import { useBackupStore } from '@stores/backup';
import { useDialogStore } from '@stores/dialog';
import { useMachineIdStore } from '@stores/machineId';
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
    appVersion: '2.2.0',
    valid: true,
    restorable: true,
    equalsCurrent: true,
  };
}

describe('ActionPanel real behavior', () => {
  beforeEach(() => {
    setActivePinia(createPinia());
    vi.clearAllMocks();
  });
  afterEach(() => vi.restoreAllMocks());

  it('renders real permission state and three actions', async () => {
    const wrapper = mount(ActionPanel);
    expect(wrapper.findAll('button')).toHaveLength(3);
    expect(wrapper.text()).toContain('当前为普通权限');

    useMachineIdStore().hasPermission = true;
    await wrapper.vm.$nextTick();
    expect(wrapper.text()).toContain('管理员权限已获取');
  });

  it('clicking backup calls backend without any force or local dedupe', async () => {
    const dialog = useDialogStore();
    vi.spyOn(dialog, 'showSuccess').mockResolvedValue();
    mockedInvoke.mockResolvedValueOnce({ success: true, backup: backup() });
    const wrapper = mount(ActionPanel);

    const button = wrapper.findAll('button').find((item) => item.text().includes('备份机器码'))!;
    await button.trigger('click');
    await flushPromises();

    expect(mockedInvoke).toHaveBeenCalledWith('backup_machine_guid', { description: '手动备份' });
    expect(useBackupStore().backups[0].id).toBe('manual_1_pre');
    expect(mockedInvoke.mock.calls[0][1]).not.toHaveProperty('force');
    expect(dialog.showSuccess).toHaveBeenCalledWith('备份成功', expect.stringContaining('550E8400'));
  });

  it('clicking generate without permission opens elevation confirmation and calls restart', async () => {
    const dialog = useDialogStore();
    const machine = useMachineIdStore();
    const confirm = vi.spyOn(dialog, 'showConfirm').mockResolvedValue(true);
    const showSuccess = vi.spyOn(dialog, 'showSuccess').mockResolvedValue();
    const restart = vi.spyOn(machine, 'restartAsAdmin').mockResolvedValue({ success: true, message: '正在重启' });
    const wrapper = mount(ActionPanel);

    const button = wrapper.findAll('button').find((item) => item.text().includes('随机生成'))!;
    await button.trigger('click');
    await flushPromises();

    expect(confirm).toHaveBeenCalledWith(expect.objectContaining({ title: '需要管理员权限' }));
    expect(restart).toHaveBeenCalledTimes(1);
    expect(showSuccess).toHaveBeenCalledWith('正在重启', expect.stringContaining('管理员'));
  });
});
