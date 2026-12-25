import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { flushPromises, mount, type VueWrapper } from '@vue/test-utils';
import { createPinia, setActivePinia } from 'pinia';
import AlertDialog from '@components/ui/AlertDialog.vue';
import ConfirmDialog from '@components/ui/ConfirmDialog.vue';
import PermissionBadge from '@components/ui/PermissionBadge.vue';
import CurrentMachineId from '@components/features/CurrentMachineId.vue';
import AppHeader from '@components/layout/AppHeader.vue';
import AppFooter from '@components/layout/AppFooter.vue';
import { useDialogStore } from '@stores/dialog';
import { useMachineIdStore } from '@stores/machineId';
import { useToastStore } from '@stores/toast';
import type { AlertType, ConfirmType } from '@types';
import { clickEl, clickOutsideOverlay, dialogEl, maybeDialog, pressEscape, settle } from '../helpers/dom';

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

const wrappers: Array<VueWrapper> = [];
function mountTracked(comp: unknown): VueWrapper {
  const w = mount(comp as never, { attachTo: document.body }) as unknown as VueWrapper;
  wrappers.push(w);
  return w;
}

describe('UI shell built on BaseDialog and stores', () => {
  beforeEach(() => {
    setActivePinia(createPinia());
    vi.clearAllMocks();
    document.body.innerHTML = '';
  });
  afterEach(() => {
    while (wrappers.length) wrappers.pop()?.unmount();
    document.body.innerHTML = '';
    vi.restoreAllMocks();
  });

  it.each(alertTypes)('AlertDialog type %s renders accessible dialog with pre-line text and closes via button', async (type) => {
    const dialog = useDialogStore();
    const pending = dialog.showAlert({ title: `标题-${type}`, message: '第一行\n第二行', type });
    mountTracked(AlertDialog);
    await settle(30);

    const el = dialogEl();
    expect(el.textContent).toContain(`标题-${type}`);
    expect(el.querySelector('p')?.className).toContain('whitespace-pre-line');
    expect(el.querySelector('h2, h3')).not.toBeNull();

    const btns = Array.from(el.querySelectorAll('button')).filter((b) => b.textContent?.includes('确定'));
    await clickEl(btns[0]);
    await pending;
    expect(dialog.alertVisible).toBe(false);
  });

  it('AlertDialog type=error cannot be dismissed by overlay click or Esc; info alert can be dismissed by Esc', async () => {
    const dialog = useDialogStore();
    mountTracked(AlertDialog);
    const errPromise = dialog.showError('严重错误', '请仔细阅读\n再处理');
    await settle(30);
    await clickOutsideOverlay();
    expect(dialog.alertVisible).toBe(true);
    expect(maybeDialog()).not.toBeNull();
    pressEscape();
    await settle(30);
    expect(dialog.alertVisible).toBe(true);

    const footerBtn = Array.from(dialogEl().querySelectorAll('button')).find((b) => b.textContent?.includes('确定'))!;
    await clickEl(footerBtn);
    await errPromise;
    expect(dialog.alertVisible).toBe(false);

    const infoPromise = dialog.showAlert({ title: '普通提示', message: '信息', type: 'info' });
    await settle(40);
    pressEscape();
    await settle(40);
    expect(dialog.alertVisible).toBe(false);
    await infoPromise;
  });

  it.each(confirmTypes)('ConfirmDialog type %s confirms via last footer button', async (type) => {
    const dialog = useDialogStore();
    const pending = dialog.showConfirm({
      title: `确认-${type}`,
      message: '第一行\n第二行',
      type,
      variant: type === 'delete' ? 'destructive' : 'default',
    });
    mountTracked(ConfirmDialog);
    await settle(30);
    expect(dialogEl().textContent).toContain(`确认-${type}`);
    const cancel = Array.from(dialogEl().querySelectorAll('button')).find((b) => b.textContent?.trim() === '取消')!;
    const confirm = Array.from(dialogEl().querySelectorAll('button')).find((b) => b.textContent?.trim() === (confirmTypes.includes(type) ? '确认' : '')) || Array.from(dialogEl().querySelectorAll('button')).pop()!;
    expect(confirm !== cancel).toBe(true);
    await clickEl(confirm);
    await expect(pending).resolves.toBe(true);
    expect(dialog.confirmVisible).toBe(false);
  });

  it('ConfirmDialog cancels via cancel button and resolves false', async () => {
    const dialog = useDialogStore();
    const pending = dialog.showConfirm({ title: '取消测试', message: '内容', type: 'restore', variant: 'default' });
    mountTracked(ConfirmDialog);
    await settle(30);
    const cancel = Array.from(dialogEl().querySelectorAll('button')).find((b) => b.textContent?.trim() === '取消')!;
    await clickEl(cancel);
    await expect(pending).resolves.toBe(false);
  });

  it('PermissionBadge is a keyboard-focusable button using permissionLoading and neutral info toast', async () => {
    const machine = useMachineIdStore();
    const toast = useToastStore();
    const dialog = useDialogStore();
    machine.hasPermission = false;
    machine.isLoading = true;
    const wrapper = mountTracked(PermissionBadge);
    expect(wrapper.element.tagName).toBe('BUTTON');
    expect(wrapper.attributes('aria-label')).toBeTruthy();
    expect(wrapper.text()).toContain('普通用户');
    expect(wrapper.text()).not.toContain('检测中');

    machine.permissionLoading = true;
    await wrapper.vm.$nextTick();
    expect(wrapper.text()).toContain('检测中');

    machine.permissionLoading = false;
    machine.isLoading = false;
    await wrapper.vm.$nextTick();
    mockedInvoke.mockResolvedValueOnce({ success: true, hasPermission: false, method: 'registry_write' });
    await wrapper.trigger('click');
    await flushPromises();
    expect(mockedInvoke).toHaveBeenCalledWith('check_permission_command');
    expect(toast.toasts.some((t) => t.type === 'info')).toBe(true);
    expect(dialog.alertVisible).toBe(false);

    machine.permissionError = '检测异常';
    await wrapper.vm.$nextTick();
    expect(wrapper.text()).toContain('检测失败');
  });

  it('CurrentMachineId prioritizes currentGuid over read error and uses toast for refresh/copy', async () => {
    const machine = useMachineIdStore();
    const toast = useToastStore();
    const dialog = useDialogStore();
    machine.currentGuid = A;
    machine.source = 'HKLM\\SOFTWARE\\Microsoft\\Cryptography';
    machine.error = '上次读取失败';
    mockedWriteText.mockResolvedValue(undefined);
    const wrapper = mountTracked(CurrentMachineId);
    expect(wrapper.text()).toContain(A);
    expect(wrapper.text()).not.toContain('发生错误');

    const copy = wrapper.findAll('button').find((b) => b.text().includes('复制'))!;
    await copy.trigger('click');
    await flushPromises();
    expect(mockedWriteText).toHaveBeenCalledWith(A);
    expect(toast.toasts.some((t) => t.type === 'success' && t.message.includes('复制'))).toBe(true);
    expect(dialog.alertVisible).toBe(false);

    const read = vi.spyOn(machine, 'readMachineId').mockResolvedValue({ success: true, message: 'ok' });
    const refresh = wrapper.findAll('button').find((b) => b.text().includes('刷新'))!;
    await refresh.trigger('click');
    await flushPromises();
    expect(read).toHaveBeenCalled();
    expect(toast.toasts.filter((t) => t.type === 'success').length).toBeGreaterThanOrEqual(2);
  });

  it('AppHeader and AppFooter show backend version, honest snapshot text and working help/about dialogs', async () => {
    const machine = useMachineIdStore();
    machine.appVersion = '3.1.0';
    mountTracked(AppHeader);
    expect(document.body.textContent).toContain('v3.1.0');

    const footer = mountTracked(AppFooter);
    expect(footer.text()).toContain('版本 3.1.0');
    expect(footer.text()).toContain('每次写入前自动保存');
    expect(footer.text()).not.toContain('修改注册表前请备份您的数据');

    const helpBtn = footer.findAll('button').find((b) => b.text() === '帮助文档')!;
    const aboutBtn = footer.findAll('button').find((b) => b.text() === '关于')!;
    expect(helpBtn.exists()).toBe(true);
    expect(aboutBtn.exists()).toBe(true);

    await helpBtn.trigger('click');
    await settle(30);
    expect(maybeDialog()?.textContent).toContain('帮助');
    pressEscape();
    await settle(30);

    await aboutBtn.trigger('click');
    await settle(30);
    expect(maybeDialog()?.textContent).toContain('3.1.0');
  });
});
