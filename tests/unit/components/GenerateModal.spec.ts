import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { flushPromises, mount } from '@vue/test-utils';
import { createPinia, setActivePinia } from 'pinia';
import GenerateModal from '@components/modals/GenerateModal.vue';
import { useDialogStore } from '@stores/dialog';
import { useMachineIdStore } from '@stores/machineId';

const A = '550E8400-E29B-41D4-A716-446655440000';
const B = '12345678-1234-4234-8234-123456789012';

function mountModal() {
  const dialog = useDialogStore();
  return {
    dialog,
    wrapper: mount(GenerateModal, { global: { stubs: { Teleport: true } } }),
  };
}

describe('GenerateModal uses backend preview only', () => {
  beforeEach(() => {
    setActivePinia(createPinia());
    vi.clearAllMocks();
  });
  afterEach(() => vi.restoreAllMocks());

  it('displays backend-issued GUID and submits only its previewId', async () => {
    const dialog = useDialogStore();
    const machine = useMachineIdStore();
    machine.currentGuid = A;
    const preview = vi.spyOn(machine, 'previewRandomGuid').mockResolvedValue({
      success: true,
      data: { previewId: 'preview_server_1', guid: B, expiresAt: 1799999999999 },
    });
    vi.spyOn(dialog, 'showConfirm').mockResolvedValue(true);
    const showSuccess = vi.spyOn(dialog, 'showSuccess').mockResolvedValue();
    const generate = vi.spyOn(machine, 'generateRandomMachineId').mockResolvedValue({
      success: true,
      message: '已生成',
      status: 'committed',
      warnings: [],
    });
    const { dialog: modalDialog, wrapper } = mountModal();
    modalDialog.generateModalVisible = true;
    await wrapper.vm.$nextTick();
    await flushPromises();

    expect(preview).toHaveBeenCalledTimes(1);
    expect(wrapper.text()).toContain(B);
    const confirm = wrapper.findAll('button').find((button) => button.text().includes('确认替换'))!;
    expect(confirm.attributes('disabled')).toBeUndefined();

    await wrapper.find('input[placeholder="随机生成的新机器码"]').setValue('为测试生成');
    await confirm.trigger('click');
    await flushPromises();

    expect(generate).toHaveBeenCalledWith('为测试生成', 'preview_server_1');
    expect(dialog.showConfirm).toHaveBeenCalledWith(
      expect.objectContaining({
        message: expect.stringContaining(A),
      })
    );
    expect(showSuccess).toHaveBeenCalledWith('生成成功', '已生成');
  });

  it('shows preview failure and never fabricates or writes a frontend GUID', async () => {
    const dialog = useDialogStore();
    const machine = useMachineIdStore();
    vi.spyOn(machine, 'previewRandomGuid').mockResolvedValue({
      success: false,
      error: '后端 CSPRNG 不可用',
    });
    const generate = vi.spyOn(machine, 'generateRandomMachineId');
    const { dialog: modalDialog, wrapper } = mountModal();
    modalDialog.generateModalVisible = true;
    await wrapper.vm.$nextTick();
    await flushPromises();

    expect(wrapper.text()).toContain('后端 CSPRNG 不可用');
    expect(wrapper.text()).not.toContain(B);
    const confirm = wrapper.findAll('button').find((button) => button.text().includes('确认替换'))!;
    expect(confirm.attributes('disabled')).toBeDefined();
    expect(generate).not.toHaveBeenCalled();
    expect(dialog.generateModalVisible).toBe(true);
  });
});
