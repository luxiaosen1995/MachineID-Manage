<template>
  <button
    type="button"
    :class="badgeClass"
    :aria-label="ariaLabel"
    :title="tooltipText"
    :disabled="permissionLoading"
    @click="handleClick"
  >
    <RefreshCw v-if="permissionLoading" class="w-3.5 h-3.5 animate-spin" />
    <Shield v-else-if="hasPermission && !permissionError" class="w-3.5 h-3.5" />
    <ShieldAlert v-else class="w-3.5 h-3.5" />
    <span>{{ badgeText }}</span>
  </button>
</template>

<script setup lang="ts">
import { computed } from 'vue';
import { Shield, ShieldAlert, RefreshCw } from 'lucide-vue-next';
import { useMachineIdStore } from '@stores';
import { useToastStore } from '@stores/toast';
import { storeToRefs } from 'pinia';

const machineIdStore = useMachineIdStore();
const toastStore = useToastStore();

const { hasPermission, permissionError, permissionLoading, isPermissionStale } =
  storeToRefs(machineIdStore);

const badgeClass = computed(() => {
  const base =
    'inline-flex items-center gap-1.5 px-2.5 py-1 rounded-full text-xs font-medium border transition-colors cursor-pointer focus:outline-none focus-visible:ring-2 focus-visible:ring-blue-400 disabled:cursor-wait';
  if (permissionLoading.value) {
    return `${base} bg-slate-800 text-slate-300 border-slate-600`;
  }
  if (permissionError.value) {
    return `${base} bg-red-500/10 text-red-300 border-red-500/30 hover:bg-red-500/20`;
  }
  if (hasPermission.value) {
    return `${base} bg-emerald-500/10 text-emerald-300 border-emerald-500/30 hover:bg-emerald-500/20`;
  }
  return `${base} bg-amber-500/10 text-amber-200 border-amber-500/30 hover:bg-amber-500/20`;
});

const badgeText = computed(() => {
  if (permissionLoading.value) return '检测中';
  if (permissionError.value) return '检测失败';
  if (hasPermission.value) return '管理员';
  return '普通用户';
});

const ariaLabel = computed(() => `权限状态：${badgeText.value}，点击刷新权限检测`);

const tooltipText = computed(() => {
  if (permissionLoading.value) return '正在重新检测权限…';
  if (isPermissionStale.value || permissionError.value) return '点击刷新权限检测状态';
  if (hasPermission.value) return '当前以管理员身份运行，写入时无需再弹 UAC';
  return '当前进程未提升；执行写入时会单独请求一次 UAC 提权';
});

async function handleClick() {
  if (permissionLoading.value) return;

  const result = await machineIdStore.refreshPermission();
  if (!result.success) {
    toastStore.showToast(result.error || '权限检测失败，请稍后重试', {
      type: 'warning',
      title: '权限检测未成功',
    });
    return;
  }
  toastStore.showToast(
    result.data?.hasPermission
      ? '权限状态已刷新：当前为管理员权限，写入时可直接执行'
      : '权限状态已刷新：当前为普通权限，写入时会弹一次系统 UAC 授权',
    { type: 'info', title: '权限状态' }
  );
}
</script>
