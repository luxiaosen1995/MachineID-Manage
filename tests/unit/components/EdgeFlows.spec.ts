import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { flushPromises, mount, type VueWrapper } from '@vue/test-utils';
import { createPinia, setActivePinia } from 'pinia';
import RecoveryAlertCard from '@components/features/RecoveryAlertCard.vue';
import ConfirmDialog from '@components/ui/ConfirmDialog.vue';
import GenerateModal from '@components/modals/GenerateModal.vue';
import ReplaceModal from '@components/modals/ReplaceModal.vue';
import PermissionBadge from '@components/ui/PermissionBadge.vue';
import CurrentMachineId from '@components/features/CurrentMachineId.vue';
import BaseDialog from '@components/ui/BaseDialog.vue';
import AlertDialog from '@components/ui/AlertDialog.vue';
import { useDialogStore } from '@stores/dialog';
import { useMachineIdStore } from '@stores/machineId';
import { useToastStore } from '@stores/toast';
import { clickEl, dialogEl, findInDialog, maybeDialog, setInputValue, settle } from '../helpers/dom';

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }));
vi.mock('@tauri-apps/plugin-clipboard-manager', () => ({ writeText: vi.fn() }));

import { writeText } from '@tauri-apps/plugin-clipboard-manager';
const mockedWriteText = vi.mocked(writeText);

const A = '550E8400-E29B-41D4-A716-446655440000';
const B = '12345678-1234-4234-8234-123456789012';
const C = '12345678-1234-4234-8234-1234567890ab';

const wrappers: Array<VueWrapper> = [];
function track(w: VueWrapper): VueWrapper {
  wrappers.push(w);
  return w;
}

function dialogText(): string {
  return document.querySelector('[role="dialog"]')?.textContent || '';
}

describe('component edge flows and branches', () => {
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

  it('RecoveryAlertCard cancel confirm does not call recover; UAC cancel toasts info; generic failure sets inline error', async () => {
    const store = useMachineIdStore();
    store.recoveryReport = {
      operationId: 'op1',
      kind: 'replace',
      status: 'inconsistent',
      wasInterrupted: false,
      originalGuid: A,
      targetGuid: B,
      currentGuid: null,
      backupId: 'op1_pre',
      message: '未知差异',
      reportedAt: 1,
    };
    store.operationBusy = false;
    track(mount(RecoveryAlertCard, { attachTo: document.body }));
    track(mount(ConfirmDialog, { attachTo: document.body }));

    expect(document.body.textContent).toContain('无法读取或非标准格式');
    const recoverBtn = Array.from(document.querySelectorAll('button')).find((b) => b.textContent?.includes('恢复到写前快照'))!;
    await clickEl(recoverBtn);
    await settle(30);
    expect(maybeDialog()).not.toBeNull();
    const cancelBtn = Array.from(dialogEl().querySelectorAll('button')).find((b) => b.textContent?.includes('暂不处理'))!;
    await clickEl(cancelBtn);
    await settle(30);
    expect(vi.mocked(await import('@tauri-apps/api/core')).invoke).not.toHaveBeenCalledWith('recover_from_inconsistent_command', expect.anything());

    vi.spyOn(store, 'recoverFromInconsistent').mockResolvedValueOnce({ success: false, code: 'elevationCancelled', error: '取消' });
    await clickEl(recoverBtn);
    await settle(30);
    const okBtn = Array.from(dialogEl().querySelectorAll('button')).find((b) => b.textContent?.includes('确认恢复'))!;
    await clickEl(okBtn);
    await flushPromises();
    expect(useToastStore().toasts.some((t) => t.type === 'info')).toBe(true);

    vi.spyOn(store, 'recoverFromInconsistent').mockResolvedValueOnce({ success: false });
    await clickEl(recoverBtn);
    await settle(30);
    const okBtn2 = Array.from(dialogEl().querySelectorAll('button')).find((b) => b.textContent?.includes('确认恢复'))!;
    await clickEl(okBtn2);
    await flushPromises();
    expect(document.body.textContent).toContain('恢复未完成，请复制诊断信息后排查');
  });

  it('RecoveryAlertCard clipboard fallback and interrupted status label', async () => {
    const store = useMachineIdStore();
    store.recoveryReport = {
      operationId: 'op_i',
      kind: 'generate',
      status: 'interrupted',
      wasInterrupted: true,
      originalGuid: A,
      targetGuid: B,
      backupId: 'op_i_pre',
      message: '中断',
      reportedAt: 2,
    };
    track(mount(RecoveryAlertCard, { attachTo: document.body }));
    expect(document.body.textContent).toContain('操作中断');

    mockedWriteText.mockRejectedValueOnce(new Error('no clipboard'));
    const navSpy = vi.spyOn(navigator, 'clipboard', 'get').mockReturnValue({
      writeText: vi.fn().mockRejectedValue(new Error('no nav')),
    } as unknown as Clipboard);
    const btn = Array.from(document.querySelectorAll('button')).find((b) => b.textContent?.includes('复制诊断信息'))!;
    await clickEl(btn);
    await flushPromises();
    expect(useToastStore().toasts.some((t) => t.type === 'warning')).toBe(true);
    navSpy.mockRestore();
  });

  it('GenerateModal preview error then manual regenerate succeeds; warnings and rolledBack handled without modal success', async () => {
    const machine = useMachineIdStore();
    machine.currentGuid = A;
    machine.hasPermission = true;
    const preview = vi
      .spyOn(machine, 'previewRandomGuid')
      .mockResolvedValueOnce({ success: false, error: '首次失败' })
      .mockResolvedValueOnce({ success: true, data: { previewId: 'p2', guid: C, expiresAt: Math.floor(Date.now() / 1000) + 120 } });
    const generate = vi
      .spyOn(machine, 'generateRandomMachineId')
      .mockResolvedValueOnce({ success: false, status: 'rolledBack', message: '回滚保护' })
      .mockResolvedValueOnce({ success: true, message: '', status: 'committed', warnings: ['历史补齐中'] });

    useDialogStore().generateModalVisible = true;
    track(mount(GenerateModal, { attachTo: document.body }));
    await flushPromises();
    await settle(30);
    expect(document.body.textContent).toContain('首次失败');

    const regen = document.querySelector('button[aria-label="重新生成预览"]') as HTMLButtonElement;
    await clickEl(regen);
    await flushPromises();
    expect(preview).toHaveBeenCalledTimes(2);
    expect(dialogText()).toContain(C);

    await clickEl(findInDialog('确认替换')!);
    await flushPromises();
    expect(useToastStore().toasts.some((t) => t.type === 'warning')).toBe(true);

    await clickEl(findInDialog('确认替换')!);
    await flushPromises();
    await settle(20);
    expect(generate).toHaveBeenCalledTimes(2);
    expect(useDialogStore().generateModalVisible).toBe(false);
  });

  it('GenerateModal preview refresh failure and inconsistent outcome surface errors', async () => {
    const machine = useMachineIdStore();
    vi.spyOn(machine, 'previewRandomGuid')
      .mockResolvedValueOnce({ success: true, data: { previewId: 'p_ok', guid: B, expiresAt: Date.now() + 120000 } })
      .mockResolvedValue({ success: false, error: '刷新也失败' });
    vi.spyOn(machine, 'generateRandomMachineId')
      .mockResolvedValueOnce({ success: false, code: 'previewExpired', error: '过期' })
      .mockResolvedValueOnce({ success: false, status: 'inconsistent', message: '不一致-生' });

    const showError = vi.spyOn(useDialogStore(), 'showError').mockResolvedValue();
    useDialogStore().generateModalVisible = true;
    track(mount(GenerateModal, { attachTo: document.body }));
    await flushPromises();
    await settle(20);

    await clickEl(findInDialog('确认替换')!);
    await flushPromises();
    expect(document.body.textContent).toContain('刷新也失败');

    useDialogStore().generateModalVisible = false;
    await settle(10);
    vi.spyOn(machine, 'previewRandomGuid').mockResolvedValue({
      success: true,
      data: { previewId: 'p_ok2', guid: C, expiresAt: Date.now() + 120000 },
    });
    useDialogStore().generateModalVisible = true;
    await flushPromises();
    await settle(30);
    await clickEl(findInDialog('确认替换')!);
    await flushPromises();
    expect(showError).toHaveBeenCalledWith('状态不一致，请立即恢复', expect.stringContaining('不一致-生'));
  });

  it('ReplaceModal admin banner, cancel close and generic error fallback; handleInput strips invalid chars', async () => {
    const machine = useMachineIdStore();
    machine.currentGuid = A;
    machine.hasPermission = true;
    useDialogStore().replaceModalVisible = true;
    track(mount(ReplaceModal, { attachTo: document.body }));
    await flushPromises();
    await settle(20);
    expect(dialogText()).toContain('已具备管理员权限');

    const input = document.querySelector('#replace-guid-input') as HTMLInputElement;
    await setInputValue(input, B.slice(0, 10) + 'zz' + B.slice(12));
    await flushPromises();
    expect(input.value).not.toContain('Z');
    expect((findInDialog('确认替换') as HTMLButtonElement).disabled).toBe(true);

    await setInputValue(input, B);
    vi.spyOn(machine, 'writeMachineId').mockResolvedValueOnce({ success: false });
    await clickEl(findInDialog('确认替换')!);
    await flushPromises();
    expect(dialogText()).toContain('替换过程中发生错误');

    await clickEl(findInDialog('取消')!);
    await settle(20);
    expect(useDialogStore().replaceModalVisible).toBe(false);
  });

  it('PermissionBadge admin refresh, error toast; CurrentMachineId failure toasts and empty state', async () => {
    const machine = useMachineIdStore();
    machine.hasPermission = true;
    track(mount(PermissionBadge, { attachTo: document.body }));
    vi.mocked(await import('@tauri-apps/api/core')).invoke.mockResolvedValueOnce({ success: true, hasPermission: true, method: 'registry_write' });
    await clickEl(document.querySelector('button')!);
    await flushPromises();
    expect(useToastStore().toasts.some((t) => t.type === 'info' && t.message.includes('管理员'))).toBe(true);

    vi.mocked(await import('@tauri-apps/api/core')).invoke.mockRejectedValueOnce({ code: 'unknown', message: '权限超时' });
    await clickEl(document.querySelector('button')!);
    await flushPromises();
    expect(useToastStore().toasts.some((t) => t.type === 'warning')).toBe(true);
    expect(document.body.textContent).toContain('检测失败');

    machine.error = null;
    machine.currentGuid = '';
    machine.isLoading = false;
    const cur = track(mount(CurrentMachineId, { attachTo: document.body }));
    expect(document.body.textContent).toContain('无法读取机器码');

    vi.spyOn(machine, 'copyToClipboard').mockResolvedValueOnce(false);
    machine.currentGuid = A;
    await flushPromises();
    const copyBtn = cur.findAll('button').find((b) => b.text().includes('复制'))!;
    await copyBtn.trigger('click');
    await flushPromises();
    expect(useToastStore().toasts.some((t) => t.type === 'error')).toBe(true);

    vi.spyOn(machine, 'readMachineId').mockResolvedValueOnce({ success: false, error: '读取失败详情' });
    const refreshBtn = cur.findAll('button').find((b) => b.text().includes('刷新'))!;
    await refreshBtn.trigger('click');
    await flushPromises();
    expect(useToastStore().toasts.some((t) => t.type === 'warning' && t.message.includes('读取失败详情'))).toBe(true);
  });

  it('BaseDialog close X button emits close; AlertDialog without confirmText uses 确定 fallback', async () => {
    const wrapper = track(mount(BaseDialog, {
      attachTo: document.body,
      props: { open: true, title: '纯标题弹窗' },
    }));
    await settle(30);
    const closeX = dialogEl().querySelector('button[aria-label="关闭"]') as HTMLButtonElement;
    await clickEl(closeX);
    expect(wrapper.emitted('update:open')?.[0]).toEqual([false]);
    wrapper.unmount();

    const dialog = useDialogStore();
    const p = dialog.showAlert({ title: '无按钮文案', message: '正文', type: 'info', confirmText: 'x' });
    dialog.alertConfig.confirmText = '';
    track(mount(AlertDialog, { attachTo: document.body }));
    await settle(30);
    const btn = Array.from(dialogEl().querySelectorAll('button')).pop()!;
    expect(btn.textContent?.trim()).toBe('确定');
    await clickEl(btn);
    await p;
    expect(dialog.alertVisible).toBe(false);
  });
});
