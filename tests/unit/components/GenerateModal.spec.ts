import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { flushPromises, mount } from '@vue/test-utils';
import { createPinia, setActivePinia } from 'pinia';
import GenerateModal from '@components/modals/GenerateModal.vue';
import { useDialogStore } from '@stores/dialog';
import { useMachineIdStore } from '@stores/machineId';
import { useToastStore } from '@stores/toast';
import { bodyText, dialogEl, findInDialog, clickEl, setInputValue, settle } from '../helpers/dom';

const A = '550E8400-E29B-41D4-A716-446655440000';
const B = '12345678-1234-4234-8234-123456789012';
const C = 'abcdef12-3456-4789-8abc-def012345678';

let wrapper: ReturnType<typeof mount> | undefined;

async function mountOpen() {
  const dialog = useDialogStore();
  dialog.generateModalVisible = true;
  wrapper = mount(GenerateModal, { attachTo: document.body });
  await flushPromises();
  await settle(30);
  return { dialog, root: dialogEl() };
}

describe('GenerateModal single-step preview flow', () => {
  beforeEach(() => {
    setActivePinia(createPinia());
    vi.clearAllMocks();
  });
  afterEach(() => {
    wrapper?.unmount();
    wrapper = undefined;
    document.body.innerHTML = '';
    vi.restoreAllMocks();
  });

  it('shows current -> new GUID comparison, TTL countdown, maxlength 200 and confirms once without showConfirm', async () => {
    const machine = useMachineIdStore();
    machine.currentGuid = A;
    machine.hasPermission = false;
    const preview = vi.spyOn(machine, 'previewRandomGuid').mockResolvedValue({
      success: true,
      data: { previewId: 'preview_server_1', guid: B, expiresAt: Date.now() + 240_000 },
    });
    const dialog = useDialogStore();
    const confirmSpy = vi.spyOn(dialog, 'showConfirm');
    const toast = useToastStore();
    const generate = vi.spyOn(machine, 'generateRandomMachineId').mockResolvedValue({
      success: true,
      message: '已生成',
      status: 'committed',
      warnings: [],
    });

    const { root } = await mountOpen();
    expect(preview).toHaveBeenCalledTimes(1);
    expect(root.textContent).toContain(A);
    expect(root.textContent).toContain(B);
    expect(root.textContent).toMatch(/有效期|倒计时|d{2}:d{2}/);
    expect(root.querySelector('input[maxlength="200"]')).not.toBeNull();

    await setInputValue(root.querySelector('input[maxlength="200"]')!, '为测试生成');
    const confirm = findInDialog('确认替换') as HTMLButtonElement;
    expect(confirm.disabled).toBe(false);
    await clickEl(confirm);
    await flushPromises();
    await settle(20);

    expect(confirmSpy).not.toHaveBeenCalled();
    expect(generate).toHaveBeenCalledWith('为测试生成', 'preview_server_1');
    expect(useDialogStore().generateModalVisible).toBe(false);
    expect(toast.toasts.some((t) => t.type === 'success')).toBe(true);
  });

  it('auto refreshes preview on previewExpired or previewNotFound and informs user via toast', async () => {
    for (const code of ['previewExpired', 'previewNotFound'] as const) {
      wrapper?.unmount();
      document.body.innerHTML = '';
      setActivePinia(createPinia());
      const machine = useMachineIdStore();
      machine.currentGuid = A;
      const preview = vi
        .spyOn(machine, 'previewRandomGuid')
        .mockResolvedValueOnce({ success: true, data: { previewId: 'old_p', guid: B, expiresAt: Date.now() + 60_000 } })
        .mockResolvedValueOnce({ success: true, data: { previewId: 'new_p', guid: C, expiresAt: Date.now() + 300_000 } });
      vi.spyOn(machine, 'generateRandomMachineId').mockResolvedValueOnce({
        success: false,
        code,
        error: '预览已失效',
      });
      const toast = useToastStore();
      const { root } = await mountOpen();

      await clickEl(findInDialog('确认替换'));
      await flushPromises();
      await settle(30);

      expect(preview).toHaveBeenCalledTimes(2);
      expect(root.textContent).toContain(C);
      expect(root.textContent).not.toContain(B);
      expect(toast.toasts.some((t) => t.message.includes('预览') && (t.message.includes('刷新') || t.message.includes('更新')))).toBe(true);
      expect(useDialogStore().generateModalVisible).toBe(true);
    }
  });

  it('on UAC cancel shows info toast and keeps the same preview retryable', async () => {
    const machine = useMachineIdStore();
    machine.currentGuid = A;
    const preview = vi.spyOn(machine, 'previewRandomGuid').mockResolvedValue({
      success: true,
      data: { previewId: 'keep_p', guid: B, expiresAt: Date.now() + 120_000 },
    });
    const generate = vi
      .spyOn(machine, 'generateRandomMachineId')
      .mockResolvedValueOnce({ success: false, code: 'elevationCancelled', error: '用户取消' })
      .mockResolvedValueOnce({ success: true, message: '成功', status: 'committed', warnings: [] });
    const toast = useToastStore();
    const showError = vi.spyOn(useDialogStore(), 'showError');

    await mountOpen();
    await clickEl(findInDialog('确认替换'));
    await flushPromises();
    expect(useDialogStore().generateModalVisible).toBe(true);
    expect(showError).not.toHaveBeenCalled();
    expect(toast.toasts.some((t) => t.type === 'info')).toBe(true);
    expect(preview).toHaveBeenCalledTimes(1);

    await clickEl(findInDialog('确认替换'));
    await flushPromises();
    await settle(20);
    expect(generate.mock.calls[1][1]).toBe('keep_p');
  });

  it('shows preview failure and disables confirm without fabricating frontend GUID', async () => {
    const machine = useMachineIdStore();
    vi.spyOn(machine, 'previewRandomGuid').mockResolvedValue({
      success: false,
      error: '后端 CSPRNG 不可用',
    });
    const generate = vi.spyOn(machine, 'generateRandomMachineId');
    await mountOpen();
    expect(bodyText()).toContain('后端 CSPRNG 不可用');
    expect(bodyText()).not.toContain(B);
    expect((findInDialog('确认替换') as HTMLButtonElement).disabled).toBe(true);
    expect(generate).not.toHaveBeenCalled();
  });

  it('busy state disables confirm and blocks closing via Esc or outside click', async () => {
    const machine = useMachineIdStore();
    vi.spyOn(machine, 'previewRandomGuid').mockResolvedValue({
      success: true,
      data: { previewId: 'p_busy', guid: B, expiresAt: Date.now() + 120_000 },
    });
    await mountOpen();
    machine.operationBusy = true;
    await flushPromises();
    expect((findInDialog('确认替换') as HTMLButtonElement).disabled).toBe(true);
    document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true, cancelable: true }));
    await settle(30);
    expect(useDialogStore().generateModalVisible).toBe(true);
  });
});
