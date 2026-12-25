import { defineStore } from 'pinia';
import { ref } from 'vue';
import type { ToastItem, ToastType } from '../types/index';

const DEFAULT_DURATION_MS = 2800;
const MAX_STACK = 5;

export interface ToastOptions {
  message?: string;
  type?: ToastType;
  title?: string;
  durationMs?: number;
}

export const useToastStore = defineStore('toast', () => {
  const toasts = ref<ToastItem[]>([]);
  let nextId = 1;
  const timers = new Map<number, ReturnType<typeof setTimeout>>();

  function dismissToast(id: number): void {
    const timer = timers.get(id);
    if (timer !== undefined) {
      clearTimeout(timer);
      timers.delete(id);
    }
    toasts.value = toasts.value.filter((item) => item.id !== id);
  }

  function clearToasts(): void {
    for (const timer of timers.values()) clearTimeout(timer);
    timers.clear();
    toasts.value = [];
  }

  function showToast(
    input: string | ToastOptions,
    optionsOrType: ToastOptions | ToastType = 'info',
    durationMs: number = DEFAULT_DURATION_MS
  ): number {
    let opts: ToastOptions;
    if (typeof input !== 'string') {
      opts = input;
    } else if (typeof optionsOrType === 'object' && optionsOrType !== null) {
      opts = { ...optionsOrType, message: input };
    } else {
      opts = { message: input, type: optionsOrType, durationMs };
    }
    const id = nextId++;
    const item: ToastItem = {
      id,
      type: opts.type ?? 'info',
      title: opts.title,
      message: opts.message || '',
    };
    toasts.value.push(item);
    while (toasts.value.length > MAX_STACK) {
      const oldest = toasts.value[0];
      if (oldest) dismissToast(oldest.id);
      else break;
    }
    const ms = opts.durationMs ?? DEFAULT_DURATION_MS;
    if (ms > 0) {
      timers.set(
        id,
        setTimeout(() => {
          dismissToast(id);
        }, ms)
      );
    }
    return id;
  }

  return {
    toasts,
    showToast,
    dismissToast,
    clearToasts,
  };
});
