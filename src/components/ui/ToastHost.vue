<template>
  <div
    aria-live="polite"
    class="fixed bottom-3 right-3 z-[80] flex w-[calc(100vw-1.5rem)] max-w-sm flex-col gap-2 pointer-events-none"
  >
    <div
      v-for="toast in toastStore.toasts"
      :key="toast.id"
      data-testid="toast-item"
      role="status"
      class="pointer-events-auto flex items-start gap-2.5 rounded-xl border bg-slate-900/95 px-3 py-2.5 shadow-xl backdrop-blur-md"
      :class="borderClass(toast.type)"
    >
      <component :is="iconOf(toast.type)" class="w-4 h-4 mt-0.5 shrink-0" :class="iconColor(toast.type)" />
      <div class="min-w-0 flex-1">
        <p v-if="toast.title" class="text-xs font-semibold text-white">{{ toast.title }}</p>
        <p class="text-xs text-slate-200 leading-relaxed break-words whitespace-pre-line">{{ toast.message }}</p>
      </div>
      <button
        type="button"
        aria-label="关闭提示"
        class="shrink-0 rounded p-0.5 text-slate-400 hover:text-white focus:outline-none focus-visible:ring-1 focus-visible:ring-blue-400"
        @click="toastStore.dismissToast(toast.id)"
      >
        <X class="w-3.5 h-3.5" />
      </button>
    </div>
  </div>
</template>

<script setup lang="ts">
import { CheckCircle2, XCircle, AlertTriangle, Info, X } from 'lucide-vue-next';
import { useToastStore } from '@stores/toast';
import type { ToastType } from '@types';

const toastStore = useToastStore();

function iconOf(type: ToastType) {
  switch (type) {
    case 'success':
      return CheckCircle2;
    case 'error':
      return XCircle;
    case 'warning':
      return AlertTriangle;
    default:
      return Info;
  }
}

function iconColor(type: ToastType): string {
  switch (type) {
    case 'success':
      return 'text-emerald-400';
    case 'error':
      return 'text-red-400';
    case 'warning':
      return 'text-amber-300';
    default:
      return 'text-blue-400';
  }
}

function borderClass(type: ToastType): string {
  switch (type) {
    case 'success':
      return 'border-emerald-500/35';
    case 'error':
      return 'border-red-500/40';
    case 'warning':
      return 'border-amber-500/35';
    default:
      return 'border-blue-500/30';
  }
}
</script>
