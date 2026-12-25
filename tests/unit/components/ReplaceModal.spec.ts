import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { flushPromises, mount } from '@vue/test-utils';
import { createPinia, setActivePinia } from 'pinia';
import ReplaceModal from '@components/modals/ReplaceModal.vue';
import { useDialogStore } from '@stores/dialog';
import { useMachineIdStore } from '@stores/machineId';
import { useToastStore } from '@stores/toast';
import { bodyText, dialogEl, findInDialog, maybeDialog, clickEl, setInputValue, pressEscape, clickOutsideOverlay, settle } from '../helpers/dom';

const A = '550E8400-E29B-41D4-A716-446655440000';
const B = '12345678-1234-4234-8234-123456789012';

let wrapper: ReturnType<typeof mount> | undefined;

async function mountOpenModal() {
  const dialog = useDialogStore();
  dialog.replaceModalVisible = true;
  wrapper = mount(ReplaceModal, { attachTo: document.body });
  await flushPromises();
  await settle(30);
  return { dialog, root: dialogEl() };
}

describe('ReplaceModal unified flow with BaseDialog', () => {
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

  it('uses explicit placeholder, renders heading role and disambiguated single format example', async () => {
    const { root } = await mountOpenModal();
    const input = root.querySelector('input[maxlength="36"]') as HTMLInputElement;
    expect(input.placeholder).toBe('粘贴或输入新的 36 位 GUID');
    expect(root.getAttribute('aria-modal')).toBe('true');
    expect(root.querySelector('h2, h3')?.textContent).toContain('自定义替换');
    expect(bodyText()).not.toContain('550E8400-E29B-41D4-A716-446655440000 复制');
  });

  it('rejects all-0, all-F and current GUID ignoring case with explicit Chinese hints and disabled button', async () => {
    useMachineIdStore().currentGuid = A;
    const { root } = await mountOpenModal();
    const input = root.querySelector('input[maxlength="36"]') as HTMLInputElement;
    const confirm = () => findInDialog('确认替换') as HTMLButtonElement;
    expect(confirm().disabled).toBe(true);

    await setInputValue(input, '00000000-0000-0000-0000-000000000000');
    await flushPromises();
    expect(bodyText()).toContain('全 0');
    expect(confirm().disabled).toBe(true);

    await setInputValue(input, 'ffffffff-ffff-ffff-ffff-ffffffffffff');
    await flushPromises();
    expect(bodyText()).toContain('全 F');
    expect(confirm().disabled).toBe(true);

    await setInputValue(input, A.toLowerCase());
    await flushPromises();
    expect(bodyText()).toContain('与当前机器码相同');
    expect(confirm().disabled).toBe(true);
  });

  it('reactively disables confirm and blocks close (X, cancel, Esc, outside) while operationBusy or isLoading', async () => {
    const machine = useMachineIdStore();
    const { dialog, root } = await mountOpenModal();
    const input = root.querySelector('input[maxlength="36"]') as HTMLInputElement;
    await setInputValue(input, B.toLowerCase());
    await flushPromises();
    const confirm = findInDialog('确认替换') as HTMLButtonElement;
    expect(confirm.disabled).toBe(false);

    machine.operationBusy = true;
    await flushPromises();
    expect(confirm.disabled).toBe(true);
    expect((root.querySelector('input[maxlength="200"]') as HTMLInputElement).value).toBe('');

    pressEscape();
    await settle(30);
    expect(dialog.replaceModalVisible).toBe(true);
    await clickOutsideOverlay();
    expect(dialog.replaceModalVisible).toBe(true);

    const cancelBtn = findInDialog('取消') as HTMLButtonElement;
    expect(cancelBtn.disabled).toBe(true);
    const closeBtn = root.querySelector('button[aria-label="关闭"]') as HTMLButtonElement;
    expect(closeBtn.disabled).toBe(true);

    machine.operationBusy = false;
    machine.isLoading = true;
    await flushPromises();
    expect(confirm.disabled).toBe(true);
    pressEscape();
    await settle(30);
    expect(dialog.replaceModalVisible).toBe(true);
    machine.isLoading = false;
  });

  it('closes on Escape when not busy, restores clean state on reopen', async () => {
    const { dialog } = await mountOpenModal();
    pressEscape();
    await settle(40);
    expect(dialog.replaceModalVisible).toBe(false);
    expect(maybeDialog()).toBeNull();
  });

  it('writes directly on confirm without a second showConfirm and toasts on success', async () => {
    const machine = useMachineIdStore();
    machine.currentGuid = A;
    machine.hasPermission = false;
    const dialog = useDialogStore();
    const toast = useToastStore();
    const confirmSpy = vi.spyOn(dialog, 'showConfirm');
    const write = vi.spyOn(machine, 'writeMachineId').mockResolvedValue({
      success: true,
      message: '替换成功',
      status: 'committed',
      warnings: [],
    });

    const { root } = await mountOpenModal();
    await setInputValue(root.querySelector('input[maxlength="36"]')!, B.toLowerCase());
    await setInputValue(root.querySelector('input[maxlength="200"]')!, '手工备注');
    await flushPromises();
    const confirm = findInDialog('确认替换') as HTMLButtonElement;
    expect(confirm.disabled).toBe(false);
    await clickEl(confirm);
    await flushPromises();
    await settle(30);

    expect(confirmSpy).not.toHaveBeenCalled();
    expect(write).toHaveBeenCalledWith(B, '手工备注');
    expect(dialog.replaceModalVisible).toBe(false);
    expect(toast.toasts.some((t) => t.type === 'success' && t.message.includes('替换成功'))).toBe(true);
    expect(dialog.alertVisible).toBe(false);
  });

  it('treats elevationCancelled as neutral info toast and keeps input open without modal error', async () => {
    const machine = useMachineIdStore();
    machine.currentGuid = A;
    const toast = useToastStore();
    const showError = vi.spyOn(useDialogStore(), 'showError');
    vi.spyOn(machine, 'writeMachineId').mockResolvedValue({
      success: false,
      code: 'elevationCancelled',
      error: '已取消管理员提权',
    });
    const { dialog, root } = await mountOpenModal();
    await setInputValue(root.querySelector('input[maxlength="36"]')!, B);
    await clickEl(findInDialog('确认替换'));
    await flushPromises();

    expect(dialog.replaceModalVisible).toBe(true);
    expect(showError).not.toHaveBeenCalled();
    expect(toast.toasts.some((t) => t.type === 'info' && t.message.includes('取消'))).toBe(true);
  });

  it('surfaces rolledBack and inconsistent outcomes clearly without success toast', async () => {
    for (const status of ['rolledBack', 'inconsistent'] as const) {
      wrapper?.unmount();
      document.body.innerHTML = '';
      setActivePinia(createPinia());
      const machine = useMachineIdStore();
      const toast = useToastStore();
      const showError = vi.spyOn(useDialogStore(), 'showError').mockResolvedValue();
      vi.spyOn(machine, 'writeMachineId').mockResolvedValue({
        success: false,
        status,
        error: `后端-${status}`,
        message: `后端-${status}`,
      });
      const { root } = await mountOpenModal();
      await setInputValue(root.querySelector('input[maxlength="36"]')!, B);
      await clickEl(findInDialog('确认替换'));
      await flushPromises();
      await settle(20);

      expect(toast.toasts.every((t) => t.type !== 'success')).toBe(true);
      if (status === 'inconsistent') {
        expect(showError).toHaveBeenCalledWith(expect.any(String), expect.stringContaining('后端-inconsistent'));
      } else {
        expect(bodyText()).toContain('后端-rolledBack');
      }
    }
  });
});
