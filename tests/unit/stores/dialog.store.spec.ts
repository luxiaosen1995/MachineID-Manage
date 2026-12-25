import { describe, it, expect, beforeEach } from 'vitest';
import { setActivePinia, createPinia } from 'pinia';
import { useDialogStore } from '@stores/dialog';

describe('Dialog Store', () => {
  beforeEach(() => {
    setActivePinia(createPinia());
  });

  it('has expected initial state without dead loading state', () => {
    const store = useDialogStore();
    expect(store.confirmVisible).toBe(false);
    expect(store.alertVisible).toBe(false);
    expect(store.replaceModalVisible).toBe(false);
    expect(store.generateModalVisible).toBe(false);
    expect(store.confirmConfig.title).toBe('确认操作');
    expect(store.alertConfig.title).toBe('提示');
    expect('isLoading' in store).toBe(false);
    expect('setLoading' in store).toBe(false);
  });

  it('resolves confirm and cancel as true/false and resets config defaults', async () => {
    const store = useDialogStore();
    const p1 = store.showConfirm({ title: '测试确认', message: '确认消息' });
    expect(store.confirmVisible).toBe(true);
    expect(store.confirmConfig.confirmText).toBe('确认');
    expect(store.confirmConfig.cancelText).toBe('取消');
    expect(store.confirmConfig.variant).toBe('default');
    expect(store.confirmConfig.type).toBe('confirm');
    store.confirm();
    await expect(p1).resolves.toBe(true);
    expect(store.confirmVisible).toBe(false);

    const p2 = store.showConfirm({ title: '测试取消', message: '确认消息' });
    store.cancel();
    await expect(p2).resolves.toBe(false);
  });

  it('settles previous pending confirm as false when showConfirm is re-entered', async () => {
    const store = useDialogStore();
    const first = store.showConfirm({ title: '第一个', message: '1' });
    const second = store.showConfirm({ title: '第二个', message: '2' });
    await expect(first).resolves.toBe(false);
    expect(store.confirmVisible).toBe(true);
    expect(store.confirmConfig.title).toBe('第二个');
    store.confirm();
    await expect(second).resolves.toBe(true);
  });

  it('settles previous pending alert when showAlert is re-entered', async () => {
    const store = useDialogStore();
    const first = store.showAlert({ title: '提示一', message: 'm1', type: 'info' });
    const second = store.showAlert({ title: '提示二', message: 'm2', type: 'warning' });
    await expect(first).resolves.toBeUndefined();
    expect(store.alertVisible).toBe(true);
    expect(store.alertConfig.title).toBe('提示二');
    store.closeAlert();
    await expect(second).resolves.toBeUndefined();
    expect(store.alertVisible).toBe(false);
  });

  it('supports alert helper variants and confirm variants/types', async () => {
    const store = useDialogStore();
    const s = store.showSuccess('成功', '完成');
    expect(store.alertConfig.type).toBe('success');
    store.closeAlert();
    await s;

    const e = store.showError('错误', '失败');
    expect(store.alertConfig.type).toBe('error');
    store.closeAlert();
    await e;

    const w = store.showWarning('警告', '小心');
    expect(store.alertConfig.type).toBe('warning');
    store.closeAlert();
    await w;

    const p = store.showPermissionAlert('权限', '请授权');
    expect(store.alertConfig.type).toBe('permission');
    store.closeAlert();
    await p;

    for (const type of ['confirm', 'delete', 'restore', 'permission', 'restart', 'warning'] as const) {
      const promise = store.showConfirm({ title: 't', message: 'm', type, variant: 'destructive' });
      expect(store.confirmConfig.type).toBe(type);
      expect(store.confirmConfig.variant).toBe('destructive');
      store.confirm();
      await promise;
    }
  });

  it('opens and closes replace and generate modals', () => {
    const store = useDialogStore();
    store.openReplaceModal();
    expect(store.replaceModalVisible).toBe(true);
    store.closeReplaceModal();
    expect(store.replaceModalVisible).toBe(false);
    store.openGenerateModal();
    expect(store.generateModalVisible).toBe(true);
    store.closeGenerateModal();
    expect(store.generateModalVisible).toBe(false);
  });
});
