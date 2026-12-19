import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { flushPromises, mount } from '@vue/test-utils';
import { createPinia, setActivePinia } from 'pinia';
import BackupList from '@components/features/BackupList.vue';
import { useBackupStore } from '@stores/backup';
import { useDialogStore } from '@stores/dialog';
import { useMachineIdStore } from '@stores/machineId';
import type { BackupItem } from '@types';

vi.mock('@tauri-apps/plugin-dialog', () => ({ open: vi.fn(), save: vi.fn() }));

const A = '550E8400-E29B-41D4-A716-446655440000';
const B = '12345678-1234-4234-8234-123456789012';

function backup(overrides: Partial<BackupItem> = {}): BackupItem {
  return {
    id: 'op_pre',
    operationId: 'op',
    guid: A,
    source: 'HKLM\\SOFTWARE\\Microsoft\\Cryptography',
    timestamp: 1700000000,
    reason: 'preRestore',
    registryPath: 'SOFTWARE\\Microsoft\\Cryptography',
    registryView: 'registry64',
    valueType: 1,
    rawDataHex: '00',
    sha256: 'abc',
    appVersion: '2.2.0',
    description: '写前自动备份',
    valid: true,
    restorable: true,
    equalsCurrent: false,
    ...overrides,
  };
}

function mountList(items: BackupItem[]) {
  const store = useBackupStore();
  store.backups = items;
  return { store, wrapper: mount(BackupList) };
}

describe('BackupList verified snapshot behavior', () => {
  beforeEach(() => {
    setActivePinia(createPinia());
    vi.clearAllMocks();
  });
  afterEach(() => vi.restoreAllMocks());

  it('distinguishes verified/current snapshots from damaged non-restorable records', async () => {
    const { wrapper } = mountList([
      backup({ equalsCurrent: true, description: '当前值快照' }),
      backup({
        id: 'bad',
        guid: B,
        valid: false,
        restorable: false,
        error: 'SHA-256 校验和不匹配',
        description: undefined,
      }),
    ]);

    expect(wrapper.text()).toContain('校验通过');
    expect(wrapper.text()).toContain('当前值');
    expect(wrapper.text()).toContain('已损坏 / 不可恢复');
    expect(wrapper.text()).toContain('SHA-256 校验和不匹配');
    const restoreButtons = wrapper.findAll('button').filter((button) => button.attributes('title')?.includes('快照') || button.attributes('title')?.includes('恢复'));
    expect(restoreButtons.every((button) => button.attributes('disabled') !== undefined)).toBe(true);
  });

  it('restoring a valid historical snapshot confirms, calls real store with record id, then refreshes', async () => {
    const { wrapper } = mountList([backup()]);
    const dialog = useDialogStore();
    const machine = useMachineIdStore();
    const backups = useBackupStore();
    machine.hasPermission = true;
    vi.spyOn(dialog, 'showConfirm').mockResolvedValue(true);
    const showSuccess = vi.spyOn(dialog, 'showSuccess').mockResolvedValue();
    const restore = vi.spyOn(backups, 'restoreBackup').mockResolvedValue({
      success: true,
      message: '恢复成功',
      status: 'committed',
      warnings: [],
    });
    const read = vi.spyOn(machine, 'readMachineId').mockResolvedValue({ success: true });

    const button = wrapper.findAll('button').find((item) => item.attributes('title') === '按原始内容、类型和注册表视图恢复')!;
    await button.trigger('click');
    await flushPromises();

    expect(restore).toHaveBeenCalledWith('op_pre');
    expect(read).toHaveBeenCalledTimes(1);
    expect(showSuccess).toHaveBeenCalledWith('恢复成功', '恢复成功');
  });

  it('deleting the last current-value safety backup requires and passes explicit confirmation', async () => {
    const { wrapper } = mountList([backup({ equalsCurrent: true })]);
    const dialog = useDialogStore();
    const backups = useBackupStore();
    const showConfirm = vi.spyOn(dialog, 'showConfirm').mockResolvedValue(true);
    vi.spyOn(dialog, 'showSuccess').mockResolvedValue();
    const remove = vi.spyOn(backups, 'deleteBackup').mockResolvedValue({ success: true });

    const button = wrapper.findAll('button').find((item) => item.attributes('title') === '删除')!;
    await button.trigger('click');
    await flushPromises();

    expect(showConfirm.mock.calls[0][0].title).toContain('最后一份');
    expect(remove).toHaveBeenCalledWith('op_pre', true);
  });

  it('export only runs after user picks a path; imported count is reported after reload', async () => {
    const { wrapper } = mountList([backup()]);
    const backups = useBackupStore();
    const dialog = useDialogStore();
    const { save, open } = await import('@tauri-apps/plugin-dialog');
    vi.mocked(save).mockResolvedValue('C:\\safe\\bundle.json');
    vi.mocked(open).mockResolvedValue('C:\\safe\\bundle.json');
    const exportSpy = vi.spyOn(backups, 'exportBackups').mockResolvedValue({
      success: true,
      data: { success: true, path: 'C:\\safe\\bundle.json', count: 1, sha256: 'abcd' },
    });
    const importSpy = vi.spyOn(backups, 'importBackups').mockResolvedValue({
      success: true,
      data: { success: true, path: 'C:\\safe\\bundle.json', imported: 2, skipped: 1 },
    });
    const showSuccess = vi.spyOn(dialog, 'showSuccess').mockResolvedValue();

    const exportButton = wrapper.findAll('button').find((item) => item.text() === '导出')!;
    await exportButton.trigger('click');
    await flushPromises();
    expect(exportSpy).toHaveBeenCalledWith('C:\\safe\\bundle.json');
    expect(showSuccess).toHaveBeenCalledWith('导出成功', expect.stringContaining('abcd'));

    const importButton = wrapper.findAll('button').find((item) => item.text() === '导入')!;
    await importButton.trigger('click');
    await flushPromises();
    expect(importSpy).toHaveBeenCalledWith('C:\\safe\\bundle.json');
    expect(showSuccess).toHaveBeenCalledWith(
      '导入完成',
      expect.stringContaining('新增 2 条')
    );
  });

  it.each(['rolledBack', 'inconsistent'] as const)(
    'restore %s is shown as failure and never as plain success',
    async (status) => {
      const { wrapper } = mountList([backup()]);
      const dialog = useDialogStore();
      const machine = useMachineIdStore();
      const backups = useBackupStore();
      machine.hasPermission = true;
      vi.spyOn(dialog, 'showConfirm').mockResolvedValue(true);
      const showError = vi.spyOn(dialog, 'showError').mockResolvedValue();
      const showSuccess = vi.spyOn(dialog, 'showSuccess').mockResolvedValue();
      vi.spyOn(backups, 'restoreBackup').mockResolvedValue({
        success: false,
        status,
        message: `后端-${status}`,
        warnings: [],
      });
      const button = wrapper
        .findAll('button')
        .find((item) => item.attributes('title') === '按原始内容、类型和注册表视图恢复')!;
      await button.trigger('click');
      await flushPromises();
      const title = status === 'rolledBack' ? '恢复未生效，原值已确认' : '状态不一致，请立即处理';
      expect(showError).toHaveBeenCalledWith(title, `后端-${status}`);
      expect(showSuccess).not.toHaveBeenCalled();
    }
  );

  it('without admin permission restore asks to elevate instead of calling backend', async () => {
    const { wrapper } = mountList([backup()]);
    const dialog = useDialogStore();
    const machine = useMachineIdStore();
    vi.spyOn(dialog, 'showConfirm').mockResolvedValue(true);
    const restart = vi.spyOn(machine, 'restartAsAdmin').mockResolvedValue({
      success: false,
      error: 'UAC 已取消',
    });
    const showError = vi.spyOn(dialog, 'showError').mockResolvedValue();
    const restore = vi.spyOn(useBackupStore(), 'restoreBackup');

    const button = wrapper
      .findAll('button')
      .find((item) => item.attributes('title') === '按原始内容、类型或注册表视图恢复' || item.attributes('title') === '按原始内容、类型和注册表视图恢复')!;
    await button.trigger('click');
    await flushPromises();

    expect(restart).toHaveBeenCalledTimes(1);
    expect(restore).not.toHaveBeenCalled();
    expect(showError).toHaveBeenCalledWith('重启失败', 'UAC 已取消');
  });

  it('clear failure keeps items and reports backend error', async () => {
    const { wrapper } = mountList([backup()]);
    const dialog = useDialogStore();
    const backups = useBackupStore();
    vi.spyOn(dialog, 'showConfirm').mockResolvedValue(true);
    const showError = vi.spyOn(dialog, 'showError').mockResolvedValue();
    vi.spyOn(backups, 'clearAllBackups').mockResolvedValue({
      success: false,
      error: '磁盘只读',
    });
    const clearButton = wrapper.findAll('button').find((item) => item.text() === '清空')!;
    await clearButton.trigger('click');
    await flushPromises();
    expect(showError).toHaveBeenCalledWith('清空失败', '磁盘只读');
    expect(backups.backups).toHaveLength(1);
  });

  it('copy and note editing use real store actions and surface both outcomes', async () => {
    const { wrapper } = mountList([backup()]);
    const backups = useBackupStore();
    const dialog = useDialogStore();
    const showSuccess = vi.spyOn(dialog, 'showSuccess').mockResolvedValue();
    const showError = vi.spyOn(dialog, 'showError').mockResolvedValue();
    const copy = vi.spyOn(backups, 'copyBackupGuid').mockResolvedValueOnce(true).mockResolvedValueOnce(false);
    const copyButton = wrapper.findAll('button').find((item) => item.attributes('title') === '复制')!;
    await copyButton.trigger('click');
    await flushPromises();
    await copyButton.trigger('click');
    await flushPromises();
    expect(copy).toHaveBeenCalledWith(A);
    expect(showSuccess).toHaveBeenCalledWith('复制成功', expect.stringContaining('GUID'));
    expect(showError).toHaveBeenCalledWith('复制失败', expect.any(String));

    const update = vi
      .spyOn(backups, 'updateBackupDescription')
      .mockResolvedValueOnce({ success: true, data: backup({ description: '新备注' }) })
      .mockResolvedValueOnce({ success: false, error: '写入备注失败' });
    const editButton = wrapper.findAll('button').find((item) => item.attributes('title') === '编辑备注')!;
    await editButton.trigger('click');
    const input = wrapper.find('input[placeholder="输入备注..."]');
    await input.setValue('新备注');
    const saveButton = wrapper.findAll('button').find((item) => item.attributes('title') === '保存备注')!;
    await saveButton.trigger('click');
    await flushPromises();
    expect(update).toHaveBeenCalledWith('op_pre', '新备注');
    expect(showSuccess).toHaveBeenCalledWith('保存成功', expect.stringContaining('校验和未变'));

    await editButton.trigger('click');
    await wrapper.find('input[placeholder="输入备注..."]').setValue('再次修改');
    await wrapper.findAll('button').find((item) => item.attributes('title') === '保存备注')!.trigger('click');
    await flushPromises();
    expect(showError).toHaveBeenCalledWith('保存失败', '写入备注失败');
  });

  it('cancel paths for export/import never call backend; failures report errors', async () => {
    const { wrapper } = mountList([backup()]);
    const backups = useBackupStore();
    const dialog = useDialogStore();
    const { save, open } = await import('@tauri-apps/plugin-dialog');
    vi.mocked(save).mockResolvedValueOnce(null);
    vi.mocked(open).mockResolvedValueOnce(null);
    const exportSpy = vi.spyOn(backups, 'exportBackups').mockResolvedValue({
      success: false,
      error: '导出拒绝',
    });
    const importSpy = vi.spyOn(backups, 'importBackups').mockResolvedValue({
      success: false,
      error: '导入校验失败',
    });
    const showError = vi.spyOn(dialog, 'showError').mockResolvedValue();

    await wrapper.findAll('button').find((item) => item.text() === '导出')!.trigger('click');
    await flushPromises();
    expect(exportSpy).not.toHaveBeenCalled();
    await wrapper.findAll('button').find((item) => item.text() === '导入')!.trigger('click');
    await flushPromises();
    expect(importSpy).not.toHaveBeenCalled();

    vi.mocked(save).mockResolvedValueOnce('C:\\bad\\out.json');
    vi.mocked(open).mockResolvedValueOnce('C:\\bad\\in.json');
    await wrapper.findAll('button').find((item) => item.text() === '导出')!.trigger('click');
    await flushPromises();
    await wrapper.findAll('button').find((item) => item.text() === '导入')!.trigger('click');
    await flushPromises();
    expect(showError).toHaveBeenCalledWith('导出失败', '导出拒绝');
    expect(showError).toHaveBeenCalledWith('导入失败', '导入校验失败');
  });

  it('delete failure keeps the record visible and reports the error', async () => {
    const { wrapper } = mountList([backup(), backup({ id: 'other', guid: B })]);
    const backups = useBackupStore();
    const dialog = useDialogStore();
    vi.spyOn(dialog, 'showConfirm').mockResolvedValue(true);
    const showError = vi.spyOn(dialog, 'showError').mockResolvedValue();
    vi.spyOn(backups, 'deleteBackup').mockResolvedValue({ success: false, error: '删除被拒绝' });
    const deleteButton = wrapper.findAll('button').find((item) => item.attributes('title') === '删除')!;
    await deleteButton.trigger('click');
    await flushPromises();
    expect(showError).toHaveBeenCalledWith('删除失败', '删除被拒绝');
    expect(backups.backups).toHaveLength(2);
  });
});
