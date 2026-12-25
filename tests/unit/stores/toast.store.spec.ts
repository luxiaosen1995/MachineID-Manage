import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { mount } from '@vue/test-utils';
import { nextTick } from 'vue';
import { createPinia, setActivePinia } from 'pinia';
import { useToastStore } from '@stores/toast';
import ToastHost from '@components/ui/ToastHost.vue';

describe('toast store and ToastHost', () => {
  beforeEach(() => {
    setActivePinia(createPinia());
    vi.useFakeTimers();
  });
  afterEach(() => {
    vi.useRealTimers();
    document.body.innerHTML = '';
  });

  it('auto dismisses toast after 2.5-3s and supports manual dismiss and clear', async () => {
    const store = useToastStore();
    const id = store.showToast('已复制 MachineGuid', { type: 'success', title: '复制成功' });
    expect(store.toasts).toHaveLength(1);
    expect(store.toasts[0]).toMatchObject({ id, type: 'success', title: '复制成功', message: '已复制 MachineGuid' });

    await vi.advanceTimersByTimeAsync(2499);
    expect(store.toasts).toHaveLength(1);
    await vi.advanceTimersByTimeAsync(501);
    expect(store.toasts).toHaveLength(0);

    store.showToast('手动关闭项', 'info');
    const second = store.showToast({ message: '第三个', type: 'warning', durationMs: 0 });
    expect(store.toasts).toHaveLength(2);
    store.dismissToast(second);
    expect(store.toasts.map((t) => t.message)).toEqual(['手动关闭项']);

    store.showToast('a');
    store.showToast('b');
    store.clearToasts();
    expect(store.toasts).toHaveLength(0);
  });

  it('caps stack size and renders messages with close buttons in ToastHost', async () => {
    const store = useToastStore();
    for (let i = 0; i < 8; i++) store.showToast(`消息 ${i}`, 'info', 0);
    expect(store.toasts.length).toBeLessThanOrEqual(5);

    const wrapper = mount(ToastHost, { attachTo: document.body });
    store.showToast('唯一提示文案', { type: 'error' });
    await nextTick();
    expect(document.body.textContent).toContain('唯一提示文案');
    const items = Array.from(document.querySelectorAll('[data-testid="toast-item"]'));
    const targetItem = items.find((el) => el.textContent?.includes('唯一提示文案'))!;
    const closeBtn = targetItem.querySelector('button[aria-label="关闭提示"]') as HTMLButtonElement;
    expect(closeBtn).toBeTruthy();
    closeBtn.click();
    await nextTick();
    expect(document.body.textContent).not.toContain('唯一提示文案');
    wrapper.unmount();
  });
});
