<template>
  <BaseDialog
    :open="alertVisible"
    :title="alertConfig.title"
    max-width-class="max-w-md"
    :prevent-close="isErrorAlert"
    :show-close-button="false"
    @update:open="onUpdateOpen"
  >
    <template #description>
      <component :is="iconComponent" class="inline-block w-4 h-4 mr-1.5 align-text-bottom" :class="iconClass" />{{ alertConfig.message }}
    </template>
    <template #footer>
      <Button variant="default" @click="closeAlert">
        {{ alertConfig.confirmText || '确定' }}
      </Button>
    </template>
  </BaseDialog>
</template>

<script setup lang="ts">
import { computed } from 'vue';
import { storeToRefs } from 'pinia';
import { CheckCircle2, XCircle, AlertTriangle, Info, ShieldAlert } from 'lucide-vue-next';
import { useDialogStore } from '@stores';
import Button from './Button.vue';
import BaseDialog from './BaseDialog.vue';

const dialogStore = useDialogStore();
const { alertVisible, alertConfig } = storeToRefs(dialogStore);

const isErrorAlert = computed(() => alertConfig.value.type === 'error');

const iconComponent = computed(() => {
  switch (alertConfig.value.type) {
    case 'success':
      return CheckCircle2;
    case 'error':
      return XCircle;
    case 'warning':
      return AlertTriangle;
    case 'permission':
      return ShieldAlert;
    default:
      return Info;
  }
});

const iconClass = computed(() => {
  switch (alertConfig.value.type) {
    case 'success':
      return 'text-emerald-400';
    case 'error':
      return 'text-red-400';
    case 'warning':
      return 'text-amber-400';
    case 'permission':
      return 'text-purple-400';
    default:
      return 'text-blue-400';
  }
});

function onUpdateOpen(value: boolean) {
  if (!value) dialogStore.closeAlert();
}

function closeAlert() {
  dialogStore.closeAlert();
}
</script>
