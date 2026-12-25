<script setup lang="ts">
import {
  DialogRoot,
  DialogPortal,
  DialogOverlay,
  DialogContent,
  DialogTitle,
  DialogDescription,
} from 'radix-vue';
import { X } from 'lucide-vue-next';
import { cn } from '@utils';

const props = withDefaults(
  defineProps<{
    open: boolean;
    title: string;
    busy?: boolean;
    maxWidthClass?: string;
    preventClose?: boolean;
    showCloseButton?: boolean;
  }>(),
  {
    busy: false,
    maxWidthClass: 'max-w-lg',
    preventClose: false,
    showCloseButton: true,
  }
);

const emit = defineEmits<{ 'update:open': [value: boolean] }>();

function canDismiss(): boolean {
  return !props.busy && !props.preventClose;
}

function onOpenChange(value: boolean) {
  if (value) {
    emit('update:open', true);
    return;
  }
  if (!canDismiss()) return;
  emit('update:open', false);
}

function onEscapeKeyDown(event: KeyboardEvent) {
  if (!canDismiss()) event.preventDefault();
}

function guardOutside(event: Event) {
  if (!canDismiss()) event.preventDefault();
}

function requestClose() {
  if (!canDismiss()) return;
  emit('update:open', false);
}
</script>

<template>
  <DialogRoot :open="props.open" :modal="true" @update:open="onOpenChange">
    <DialogPortal>
      <DialogOverlay
        data-testid="dialog-overlay"
        class="fixed inset-0 z-50 bg-black/70 backdrop-blur-sm"
      />
      <DialogContent
        data-testid="dialog-content"
        role="dialog"
        aria-modal="true"
        :class="
          cn(
            'fixed left-1/2 top-1/2 z-50 -translate-x-1/2 -translate-y-1/2 w-[calc(100vw-2rem)] max-h-[calc(100dvh-2rem)] flex flex-col bg-slate-800 border border-slate-600 rounded-2xl shadow-2xl focus:outline-none text-left',
            props.maxWidthClass
          )
        "
        @escape-key-down="onEscapeKeyDown"
        @pointer-down-outside="guardOutside"
        @interact-outside="guardOutside"
      >
        <div class="px-5 pt-4 pb-3 shrink-0 pr-12">
          <DialogTitle class="text-base font-semibold text-white">{{ props.title }}</DialogTitle>
          <DialogDescription
            class="mt-1.5 text-sm text-slate-300 leading-relaxed whitespace-pre-line break-words"
          >
            <slot name="description" />
          </DialogDescription>
        </div>

        <div v-if="$slots.default" class="px-5 overflow-y-auto min-h-0 flex-1">
          <slot />
        </div>

        <!-- DOM 置于正文后使打开时优先聚焦正文输入控件；绝对定位保持在右上角 -->
        <button
          v-if="props.showCloseButton"
          type="button"
          aria-label="关闭"
          :disabled="props.busy"
          class="absolute right-3.5 top-3.5 rounded-lg p-1.5 text-slate-400 hover:text-white hover:bg-slate-700 transition-colors disabled:opacity-40 disabled:cursor-not-allowed focus:outline-none focus-visible:ring-2 focus-visible:ring-blue-400"
          @click="requestClose"
        >
          <X class="w-4 h-4" />
        </button>

        <div
          v-if="$slots.footer"
          class="px-5 py-3.5 mt-3 border-t border-white/5 flex flex-wrap justify-end gap-2.5 shrink-0"
        >
          <slot name="footer" />
        </div>
      </DialogContent>
    </DialogPortal>
  </DialogRoot>
</template>
