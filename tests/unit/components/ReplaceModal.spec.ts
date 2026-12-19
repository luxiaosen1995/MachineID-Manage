import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { flushPromises, mount } from '@vue/test-utils';
import { createPinia, setActivePinia } from 'pinia';
import ReplaceModal from '@components/modals/ReplaceModal.vue';
import { useDialogStore } from '@stores/dialog';
import { useMachineIdStore } from '@stores/machineId';

const A = '550E8400-E29B-41D4-A716-446655440000';
const B = '12345678-1234-4234-8234-123456789012';

function mountModal() {
  const dialog = useDialogStore();
  dialog.replaceModalVisible = true;
  return {
    dialog,
    wrapper: mount(ReplaceModal, { global: { stubs: { Teleport: true } } }),
  };
}

describe('ReplaceModal real validation and confirmation flow', () => {
  beforeEach(() => {
    setActivePinia(createPinia());
    vi.clearAllMocks();
  });
  afterEach(() => vi.restoreAllMocks());

  it('rejects invalid input using the real isValidGuid without stubbing it', async () => {
    const { wrapper } = mountModal();
    await wrapper.vm.$nextTick();
    const input = wrapper.find('input[maxlength="36"]');
    await input.setValue('not-a-valid-guid');
    await input.trigger('blur');
    const confirm = wrapper.findAll('button').find((button) => button.text().includes('确认替换'))!;
    expect(confirm.attributes('disabled')).toBeDefined();
    expect(wrapper.text()).toContain('长度错误');
    expect(wrapper.text()).not.toContain('GUID 格式正确');
  });

  it('accepts valid lowercase input, writes canonical target and handles committed success', async () => {
    const dialog = useDialogStore();
    const machine = useMachineIdStore();
    vi.spyOn(dialog, 'showConfirm').mockResolvedValue(true);
    const showSuccess = vi.spyOn(dialog, 'showSuccess').mockResolvedValue();
    const write = vi.spyOn(machine, 'writeMachineId').mockResolvedValue({
      success: true,
      message: '替换成功',
      status: 'committed',
      warnings: [],
    });
    const { wrapper } = mountModal();
    await wrapper.vm.$nextTick();

    const input = wrapper.find('input[maxlength="36"]');
    await input.setValue(B.toLowerCase());
    await wrapper.find('input[maxlength="200"]').setValue('手工备注');
    const confirm = wrapper.findAll('button').find((button) => button.text().includes('确认替换'))!;
    expect(confirm.attributes('disabled')).toBeUndefined();
    await confirm.trigger('click');
    await flushPromises();

    expect(write).toHaveBeenCalledWith(B, '手工备注');
    expect(showSuccess).toHaveBeenCalledWith('替换成功', '替换成功');
  });

  it('shows rolledBack as failure with original intact and inconsistent with urgent recovery wording', async () => {
    for (const status of ['rolledBack', 'inconsistent'] as const) {
      setActivePinia(createPinia());
      const dialog = useDialogStore();
      const machine = useMachineIdStore();
      vi.spyOn(dialog, 'showConfirm').mockResolvedValue(true);
      const showError = vi.spyOn(dialog, 'showError').mockResolvedValue();
      vi.spyOn(machine, 'writeMachineId').mockResolvedValue({
        success: false,
        status,
        error: '后端结论',
        message: '后端结论',
        warnings: [],
      });
      const { wrapper } = mountModal();
      await wrapper.vm.$nextTick();
      await wrapper.find('input[maxlength="36"]').setValue(A);
      const confirm = wrapper.findAll('button').find((button) => button.text().includes('确认替换'))!;
      await confirm.trigger('click');
      await flushPromises();

      const title = status === 'rolledBack' ? '替换未生效，原值已确认' : '状态不一致，请立即恢复';
      expect(showError).toHaveBeenCalledWith(title, expect.any(String));
    }
  });
});
