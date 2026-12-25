import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { flushPromises, mount, type VueWrapper } from '@vue/test-utils';
import { createPinia, setActivePinia } from 'pinia';
import BackupList from '@components/features/BackupList.vue';
import { useBackupStore } from '@stores/backup';
import { useDialogStore } from '@stores/dialog';
import { useMachineIdStore } from '@stores/machineId';
import { useToastStore } from '@stores/toast';
import { invoke } from '@tauri-apps/api/core';
import type { BackupItem } from '@types';

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }));
vi.mock('@tauri-apps/plugin-clipboard-manager', () => ({ writeText: vi.fn() }));
vi.mock('@tauri-apps/plugin-dialog', () => ({ open: vi.fn(), save: vi.fn() }));

const mockedInvoke = vi.mocked(invoke);
const A = '550E8400-E29B-41D4-A716-446655440000';
const B = '12345678-1234-4234-8234-123456789012';
const C = '11111111-2222-4333-8444-555555555555';

function backup(overrides: Partial<BackupItem> = {}): BackupItem {
  return {
    id: 'op_pre',
    operationId: 'op',
    guid: A,
    source: 'HKLM\\SOFTWARE\\Microsoft\\Cryptography',
    timestamp: 1700000000,
    reason: 'preReplace',
    registryPath: 'SOFTWARE\\Microsoft\\Cryptography',
    registryView: 'registry64',
    valueType: 1,
    rawDataHex: '00',
    sha256: 'abc',
    appVersion: '3.1.0',
    description: '写前自动保护',
    valid: true,
    restorable: true,
    equalsCurrent: false,
    ...overrides,
  };
}

const mounted: Array<VueWrapper<unknown>> = [];
function mountList(items: BackupItem[]) {
  const store = useBackupStore();
  store.backups = items;
  const wrapper = mount(BackupList, { attachTo: document.body });
  mounted.push(wrapper as VueWrapper<unknown>);
  return { store, wrapper };
}

describe('BackupList grouped view and task flow', () => {
  beforeEach(() => {
    setActivePinia(createPinia());
    vi.clearAllMocks();
  });
  afterEach(() => {
    while (mounted.length) mounted.pop()?.unmount();
    document.body.innerHTML = '';
    vi.restoreAllMocks();
  });

  it('default rollback view groups pre+post into one card with note, human-readable view metadata, and no noisy green pills', () => {
    const { wrapper } = mountList([
      backup({ id: 'op_pre', timestamp: 100, operationNote: '换机调整' }),
      backup({ id: 'op_post', timestamp: 101, guid: B, reason: 'postReplace', operationNote: '换机调整' }),
    ]);
    expect(wrapper.text()).toContain(A);
    expect(wrapper.text()).toContain(B);
    expect(wrapper.text()).toContain('换机调整');
    expect(wrapper.text()).toContain('回滚点');
    expect(wrapper.text()).toContain('64 位视图 · REG_SZ');
    expect(wrapper.text()).not.toContain('registry64 · 1');
    expect(wrapper.text()).not.toContain('校验通过');
    expect(wrapper.text()).not.toContain('无备注');

    // Only one restore card, bound to pre id
    const restoreButtons = wrapper.findAll('button').filter((b) => b.text().trim() === '恢复');
    expect(restoreButtons).toHaveLength(1);
    expect(restoreButtons[0].attributes('disabled')).toBeUndefined();
  });

  it('expands folded post details and supports view mode switch plus keyword search', async () => {
    const { wrapper } = mountList([
      backup({ id: 'op_pre', timestamp: 100 }),
      backup({ id: 'op_post', timestamp: 101, guid: C, reason: 'postReplace' }),
      backup({ id: 'm1', operationId: 'm1', timestamp: 200, reason: 'manual', guid: B, description: '特殊手动标记' }),
      backup({ id: 'leg1', operationId: 'legacy_import', timestamp: 150, reason: 'manual', guid: '99999999-8888-4777-8666-555555555555' }),
    ]);

    const expand = wrapper.findAll('button').find((b) => b.text().includes('写后') || b.text().includes('详情'))!;
    await expand.trigger('click');
    expect(wrapper.text()).toContain(C);

    // Manual filter
    const manualFilter = wrapper.findAll('button').find((b) => b.text().trim() === '手动备份')!;
    await manualFilter.trigger('click');
    expect(wrapper.text()).toContain('特殊手动标记');
    expect(wrapper.text()).not.toContain('写前自动保护');

    // All records flat view shows post as standalone item
    const allFilter = wrapper.findAll('button').find((b) => b.text().trim() === '全部记录')!;
    await allFilter.trigger('click');
    expect(wrapper.text()).toContain(C);

    // Search filters by note
    const search = wrapper.find('input[type="search"]');
    await search.setValue('特殊手动标记');
    expect(wrapper.text()).toContain('特殊手动标记');
    await search.setValue('不存在的备注xyz');
    expect(wrapper.text()).toContain('没有匹配');
  });

  it('marks legacy_import independently, aborted groups as 已中止未写入, equalsCurrent as 当前值, invalid as 不可恢复', () => {
    const { wrapper } = mountList([
      backup({ id: 'leg1', operationId: 'legacy_import', guid: A, reason: 'manual' }),
      backup({ id: 'leg2', operationId: 'legacy_import', guid: B, reason: 'manual' }),
      backup({ id: 'ab_pre', operationId: 'ab', reason: 'preReplace', timestamp: 300, aborted: true }),
      backup({ id: 'cur_pre', operationId: 'cur', reason: 'manual', guid: C, timestamp: 400, equalsCurrent: true }),
      backup({ id: 'bad_pre', operationId: 'bad', timestamp: 500, guid: '77777777-7777-4777-8777-777777777777', valid: false, restorable: false, error: 'HMAC 校验失败' }),
    ]);
    const restoreButtons = wrapper.findAll('button').filter((b) => b.text().trim() === '恢复');
    // leg1、leg2 及已中止操作的写前快照（未写入，本身仍是有效回滚点）可恢复；当前值与损坏记录不可恢复
    expect(restoreButtons.filter((b) => b.attributes('disabled') === undefined).length).toBe(3);
    expect(wrapper.text()).toContain('已中止未写入');
    expect(wrapper.text()).toContain('当前值');
    expect(wrapper.text()).toContain('不可恢复');
    expect(wrapper.text()).toContain('HMAC 校验失败');
  });

  it('restoring calls confirm once with blue default variant, restores pre.id, refreshes current guid and toasts', async () => {
    const { wrapper } = mountList([backup()]);
    const dialog = useDialogStore();
    const machine = useMachineIdStore();
    machine.currentGuid = B;
    const toast = useToastStore();
    const showConfirm = vi.spyOn(dialog, 'showConfirm').mockResolvedValue(true);
    const showSuccess = vi.spyOn(dialog, 'showSuccess').mockResolvedValue();
    const restore = vi.spyOn(useBackupStore(), 'restoreBackup').mockResolvedValue({
      success: true,
      message: '快照已恢复',
      status: 'committed',
      warnings: [],
    });
    const read = vi.spyOn(machine, 'readMachineId').mockResolvedValue({ success: true });

    const btn = wrapper.findAll('button').find((b) => b.text().trim() === '恢复')!;
    await btn.trigger('click');
    await flushPromises();

    expect(showConfirm).toHaveBeenCalledTimes(1);
    expect(showConfirm.mock.calls[0][0]).toMatchObject({ variant: 'default', type: 'restore' });
    expect(showConfirm.mock.calls[0][0].message).toContain(B);
    expect(showConfirm.mock.calls[0][0].message).toContain(A);
    expect(restore).toHaveBeenCalledWith('op_pre');
    expect(read).toHaveBeenCalled();
    expect(showSuccess).not.toHaveBeenCalled();
    expect(toast.toasts.some((t) => t.type === 'success')).toBe(true);
  });

  it.each(['rolledBack', 'inconsistent'] as const)('restore %s outcome reports clear error and never plain success', async (status) => {
    const { wrapper } = mountList([backup()]);
    const dialog = useDialogStore();
    vi.spyOn(dialog, 'showConfirm').mockResolvedValue(true);
    const showError = vi.spyOn(dialog, 'showError').mockResolvedValue();
    const toast = useToastStore();
    vi.spyOn(useBackupStore(), 'restoreBackup').mockResolvedValue({
      success: false,
      status,
      message: `后端-${status}`,
      error: `后端-${status}`,
    });

    await wrapper.findAll('button').find((b) => b.text().trim() === '恢复')!.trigger('click');
    await flushPromises();
    expect(showError).toHaveBeenCalled();
    expect(showError.mock.calls[0][1]).toContain(`后端-${status}`);
    expect(toast.toasts.every((t) => t.type !== 'success')).toBe(true);
  });

  it('elevationCancelled during restore shows neutral info toast without red error modal', async () => {
    const { wrapper } = mountList([backup()]);
    const dialog = useDialogStore();
    vi.spyOn(dialog, 'showConfirm').mockResolvedValue(true);
    const showError = vi.spyOn(dialog, 'showError').mockResolvedValue();
    const toast = useToastStore();
    vi.spyOn(useBackupStore(), 'restoreBackup').mockResolvedValue({
      success: false,
      code: 'elevationCancelled',
      error: '已取消管理员提权',
    });
    await wrapper.findAll('button').find((b) => b.text().trim() === '恢复')!.trigger('click');
    await flushPromises();
    expect(showError).not.toHaveBeenCalled();
    expect(toast.toasts.some((t) => t.type === 'info')).toBe(true);
  });

  it('note edit exits only on success, keeps input and shows inline error on failure', async () => {
    const { wrapper } = mountList([backup({ description: '旧备注' })]);
    const backups = useBackupStore();
    const toast = useToastStore();
    const update = vi
      .spyOn(backups, 'updateBackupDescription')
      .mockResolvedValueOnce({ success: false, error: '备注写入被拒绝' })
      .mockResolvedValueOnce({ success: true, data: backup({ description: '新备注' }) });

    const editBtn = wrapper.find('button[aria-label="编辑备注"]');
    expect(editBtn.exists()).toBe(true);
    await editBtn.trigger('click');
    const input = wrapper.find('input[placeholder="输入备注..."]');
    await input.setValue('尝试的新备注');
    await wrapper.find('button[aria-label="保存备注"]').trigger('click');
    await flushPromises();

    expect(wrapper.find('input[placeholder="输入备注..."]').exists()).toBe(true);
    expect((wrapper.find('input[placeholder="输入备注..."]').element as HTMLInputElement).value).toBe('尝试的新备注');
    expect(wrapper.text()).toContain('备注写入被拒绝');

    await wrapper.find('button[aria-label="保存备注"]').trigger('click');
    await flushPromises();
    expect(update).toHaveBeenCalledTimes(2);
    expect(wrapper.find('input[placeholder="输入备注..."]').exists()).toBe(false);
    expect(toast.toasts.some((t) => t.type === 'success')).toBe(true);
  });

  it('renders backup load failure card with retry button and never shows 暂无备份 on load error', async () => {
    const { store, wrapper } = mountList([]);
    store.loadError = 'backups.json 解析失败';
    store.error = 'backups.json 解析失败';
    await wrapper.vm.$nextTick();

    expect(wrapper.text()).toContain('加载失败');
    expect(wrapper.text()).not.toContain('暂无备份');
    const retryBtn = wrapper.findAll('button').find((b) => b.text().includes('重试加载'))!;
    expect(retryBtn).toBeTruthy();

    mockedInvoke.mockResolvedValueOnce({ success: true, backups: [], count: 0 });
    await retryBtn.trigger('click');
    await flushPromises();
    expect(mockedInvoke).toHaveBeenCalledWith('list_backups');
    expect(store.loadError).toBeNull();
  });

  it('disables export/import/clear and restore when global write busy is active', async () => {
    const { wrapper } = mountList([backup()]);
    const machine = useMachineIdStore();
    machine.operationBusy = true;
    await wrapper.vm.$nextTick();

    for (const label of ['导出', '导入', '清空']) {
      const btn = wrapper.findAll('button').find((b) => b.text().trim() === label)!;
      expect(btn.attributes('disabled')).toBeDefined();
    }
    const restore = wrapper.findAll('button').find((b) => b.text().trim() === '恢复')!;
    expect(restore.attributes('disabled')).toBeDefined();
  });

  it('export toast mentions skippedInvalidCount; import conflict shows conflict message; delete/clear use toast on success', async () => {
    const { wrapper } = mountList([backup({ equalsCurrent: true })]);
    const backups = useBackupStore();
    const dialog = useDialogStore();
    const toast = useToastStore();
    const { save, open } = await import('@tauri-apps/plugin-dialog');
    vi.mocked(save).mockResolvedValue('C:\\safe\\bundle.json');
    vi.mocked(open).mockResolvedValue('C:\\safe\\bundle.json');

    vi.spyOn(backups, 'exportBackups').mockResolvedValue({
      success: true,
      data: { success: true, path: 'C:\\safe\\bundle.json', count: 3, sha256: 'abcd1234', skippedInvalidCount: 2 },
    });
    await wrapper.findAll('button').find((b) => b.text().trim() === '导出')!.trigger('click');
    await flushPromises();
    const exportToast = toast.toasts.find((t) => t.message.includes('导出'))!;
    expect(exportToast.message).toContain('3');
    expect(exportToast.message).toContain('2');
    expect(exportToast.message).toContain('损坏');

    vi.spyOn(backups, 'importBackups').mockResolvedValue({
      success: false,
      code: 'importConflict',
      error: '导入记录冲突：记录 ID 冲突',
    });
    const showError = vi.spyOn(dialog, 'showError').mockResolvedValue();
    await wrapper.findAll('button').find((b) => b.text().trim() === '导入')!.trigger('click');
    await flushPromises();
    expect(showError).toHaveBeenCalledWith(expect.any(String), expect.stringContaining('冲突'));

    vi.spyOn(dialog, 'showConfirm').mockResolvedValue(true);
    vi.spyOn(backups, 'deleteBackup').mockResolvedValue({ success: true });
    vi.spyOn(backups, 'clearAllBackups').mockResolvedValue({ success: true });
    const beforeCount = toast.toasts.length;
    await wrapper.find('button[aria-label="删除"]').trigger('click');
    await flushPromises();
    await wrapper.findAll('button').find((b) => b.text().trim() === '清空')!.trigger('click');
    await flushPromises();
    expect(toast.toasts.length).toBeGreaterThan(beforeCount);
  });

  it('copy button uses aria-label and toasts on success', async () => {
    const { wrapper } = mountList([backup()]);
    const backups = useBackupStore();
    vi.spyOn(backups, 'copyBackupGuid').mockResolvedValue(true);
    const toast = useToastStore();
    await wrapper.find('button[aria-label="复制 GUID"]').trigger('click');
    await flushPromises();
    expect(toast.toasts.some((t) => t.message.includes('复制'))).toBe(true);
  });
});

describe('orphan post-only card rendering', () => {
  beforeEach(() => {
    setActivePinia(createPinia());
    vi.clearAllMocks();
  });

  it('renders a single GUID badge for orphan post record without self-arrow or rollback-pair badge', () => {
    const { wrapper } = mountList([
      backup({ id: 'orphan_post', operationId: 'orphan_op', reason: 'postReplace', guid: B, description: undefined }),
    ]);
    const card = wrapper.find('[data-testid="backup-card"]');
    expect(card.exists()).toBe(true);
    expect(card.text()).toContain('替换后记录');
    expect(card.text()).not.toContain('替换回滚点');
    expect(card.findAll('code')).toHaveLength(1);
  });
});
