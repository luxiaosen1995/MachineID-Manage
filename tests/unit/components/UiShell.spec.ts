import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { flushPromises, mount } from '@vue/test-utils';
import { nextTick } from 'vue';
import { createPinia, setActivePinia } from 'pinia';
import AlertDialog from '@components/ui/AlertDialog.vue';
import ConfirmDialog from '@components/ui/ConfirmDialog.vue';
import PermissionBadge from '@components/ui/PermissionBadge.vue';
import CurrentMachineId from '@components/features/CurrentMachineId.vue';
import StatusBar from '@components/features/StatusBar.vue';
import AppHeader from '@components/layout/AppHeader.vue';
import AppFooter from '@components/layout/AppFooter.vue';
import { useDialogStore } from '@stores/dialog';
import { useMachineIdStore } from '@stores/machineId';
import { useBackupStore } from '@stores/backup';
import type { AlertType, ConfirmType } from '@types';

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }));
vi.mock('@tauri-apps/plugin-clipboard-manager', () => ({ writeText: vi.fn() }));
vi.mock('@tauri-apps/plugin-dialog', () => ({ open: vi.fn(), save: vi.fn() }));

import { invoke } from '@tauri-apps/api/core';
import { writeText } from '@tauri-apps/plugin-clipboard-manager';
const mockedInvoke = vi.mocked(invoke);
const mockedWriteText = vi.mocked(writeText);
const A = '550E8400-E29B-41D4-A716-446655440000';

const alertTypes: AlertType[] = ['info', 'success', 'error', 'warning', 'permission'];
const confirmTypes: ConfirmType[] = ['confirm', 'delete', 'restore', 'permission', 'restart', 'warning'];

describe('UI shell reflects real stores', () => {
  beforeEach(() => {
    setActivePinia(createPinia());
    vi.clearAllMocks();
  });
  afterEach(() => vi.restoreAllMocks());

  it.each(alertTypes)('AlertDialog reacts to showAlert type %s and closes', async (type) => {
    const dialog = useDialogStore();
    const pending = dialog.showAlert({ title: `标题-${type}`, message: '消息正文', type });
    const wrapper = mount(AlertDialog, { global: { stubs: { Teleport: true } } });
    await nextTick();
    expect(wrapper.text()).toContain(`标题-${type}`);
    expect(wrapper.text()).toContain('消息正文');
    await wrapper.find('button').trigger('click');
    await pending;
    expect(dialog.alertVisible).toBe(false);
    expect(wrapper.text()).not.toContain('消息正文');
  });

  it.each(confirmTypes)('ConfirmDialog reacts to %s and confirms', async (type) => {
    const dialog = useDialogStore();
    const pending = dialog.showConfirm({
      title: `确认-${type}`,
      message: '确认内容',
      type,
      variant: type === 'delete' ? 'destructive' : 'default',
    });
    const wrapper = mount(ConfirmDialog, { global: { stubs: { Teleport: true } } });
    await nextTick();
    expect(wrapper.text()).toContain(`确认-${type}`);
    const buttons = wrapper.findAll('button');
    expect(buttons.length).toBeGreaterThanOrEqual(2);
    await buttons[buttons.length - 1].trigger('click');
    await expect(pending).resolves.toBe(true);
    expect(dialog.confirmVisible).toBe(false);
  });

  it('ConfirmDialog cancels through the outline button and resolves false', async () => {
    const dialog = useDialogStore();
    const pending = dialog.showConfirm({ title: '取消测试', message: '内容' });
    const wrapper = mount(ConfirmDialog, { global: { stubs: { Teleport: true } } });
    await nextTick();
    const cancel = wrapper.findAll('button').find((button) => button.text() === '取消')!;
    await cancel.trigger('click');
    await expect(pending).resolves.toBe(false);
  });

  it('PermissionBadge shows admin, ordinary, error states and refresh calls real command', async () => {
    const machine = useMachineIdStore();
    machine.hasPermission = true;
    const wrapper = mount(PermissionBadge);
    expect(wrapper.text()).toContain('管理员');

    machine.hasPermission = false;
    await nextTick();
    expect(wrapper.text()).toContain('普通用户');

    const dialog = useDialogStore();
    const showSuccess = vi.spyOn(dialog, 'showSuccess').mockResolvedValue();
    mockedInvoke.mockResolvedValueOnce({
      success: true,
      hasPermission: false,
      method: 'registry_write',
      errorType: null,
      errorMessage: null,
      debugInfo: null,
    });
    await wrapper.trigger('click');
    await flushPromises();
    expect(mockedInvoke).toHaveBeenCalledWith('check_permission_command');
    expect(showSuccess).toHaveBeenCalledWith('需要时再提权', expect.stringContaining('UAC'));

    machine.permissionError = '检测异常';
    await nextTick();
    expect(wrapper.text()).toContain('检测失败');
  });

  it('CurrentMachineId renders value, copies through clipboard, refreshes and shows errors', async () => {
    const machine = useMachineIdStore();
    const dialog = useDialogStore();
    machine.currentGuid = A;
    machine.source = 'HKLM\\SOFTWARE\\Microsoft\\Cryptography';
    mockedWriteText.mockResolvedValueOnce(undefined);
    const showSuccess = vi.spyOn(dialog, 'showSuccess').mockResolvedValue();
    const wrapper = mount(CurrentMachineId);
    expect(wrapper.text()).toContain(A);

    const copy = wrapper.findAll('button').find((button) => button.text().includes('复制'))!;
    await copy.trigger('click');
    await flushPromises();
    expect(mockedWriteText).toHaveBeenCalledWith(A);
    expect(showSuccess).toHaveBeenCalledWith('复制成功', expect.stringContaining('MachineGuid'));

    const read = vi.spyOn(machine, 'readMachineId').mockResolvedValue({ success: true, message: 'ok' });
    const refresh = wrapper.findAll('button').find((button) => button.text().includes('刷新'))!;
    await refresh.trigger('click');
    await flushPromises();
    expect(read).toHaveBeenCalled();
    expect(showSuccess).toHaveBeenCalledWith('刷新成功', '机器码已更新');

    machine.error = '读取失败';
    await nextTick();
    expect(wrapper.text()).toContain('读取失败');
  });

  it('StatusBar maps loading, ready, error and idle states', async () => {
    const machine = useMachineIdStore();
    const backups = useBackupStore();
    const wrapper = mount(StatusBar);
    expect(wrapper.text()).toContain('初始化中');

    machine.currentGuid = A;
    await nextTick();
    expect(wrapper.text()).toContain('准备就绪');

    machine.error = '出错了';
    await nextTick();
    expect(wrapper.text()).toContain('发生错误');

    machine.error = null;
    backups.isLoading = true;
    await nextTick();
    expect(wrapper.text()).toContain('处理中');
  });

  it('Header and Footer render the version from backend state without hardcoded fallback', async () => {
    const machine = useMachineIdStore();
    machine.appVersion = '2.2.0';
    const header = mount(AppHeader);
    const footer = mount(AppFooter);
    expect(header.text()).toContain('MachineID-Manage');
    expect(header.text()).toContain('v2.2.0');
    expect(footer.text()).toContain('版本 2.2.0');
    expect(footer.text()).toContain('修改注册表前请备份您的数据');
  });
});
