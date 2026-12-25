<template>
  <BaseDialog
    :open="confirmVisible"
    :title="confirmConfig.title"
    max-width-class="max-w-md"
    @update:open="onUpdateOpen"
  >
    <template #description>
      <component :is="iconComponent" class="inline-block w-4 h-4 mr-1.5 align-text-bottom" :class="iconClass" />{{ confirmConfig.message }}
    </template>
    <template #footer>
      <Button variant="outline" @click="cancel">
        {{ confirmConfig.cancelText }}
      </Button>
      <Button :variant="confirmButtonVariant" @click="confirm">
        {{ confirmConfig.confirmText }}
      </Button>
    </template>
  </BaseDialog>
</template>

<script setup lang="ts">
import { computed } from 'vue';
import { storeToRefs } from 'pinia';
import { AlertTriangle, Trash2, RotateCcw, ShieldAlert, HelpCircle, Power } from 'lucide-vue-next';
import { useDialogStore } from '@stores';
import Button from './Button.vue';
import BaseDialog from './BaseDialog.vue';

const dialogStore = useDialogStore();
const { confirmVisible, confirmConfig } = storeToRefs(dialogStore);

const iconComponent = computed(() => {
  switch (confirmConfig.value.type) {
    case 'delete':
      return Trash2;
    case 'restore':
      return RotateCcw;
    case 'permission':
      return ShieldAlert;
    case 'restart':
      return Power;
    case 'warning':
      return AlertTriangle;
    default:
      return HelpCircle;
  }
});

const iconClass = computed(() => {
  switch (confirmConfig.value.type) {
    case 'delete':
      return 'text-red-400';
    case 'restore':
      return 'text-blue-400';
    case 'permission':
      return 'text-purple-400';
    case 'restart':
    case 'warning':
      return 'text-amber-400';
    default:
      return 'text-blue-400';
  }
});

const confirmButtonVariant = computed(() => {
  if (confirmConfig.value.type === 'restore') return 'default';
  return confirmConfig.value.variant === 'destructive' ? 'destructive' : 'default';
});

function onUpdateOpen(value: boolean) {
  if (!value) dialogStore.cancel();
}

function confirm() {
  dialogStore.confirm();
}

function cancel() {
  dialogStore.cancel();
}
</script>
