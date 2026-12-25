<template>
  <section data-testid="current-machine-id-card" class="glass-card rounded-2xl p-3 xl:p-4">
    <div class="flex items-center justify-between gap-3 mb-1.5">
      <div class="flex items-center gap-2.5 min-w-0">
        <div class="icon-container w-8 h-8 rounded-lg shrink-0">
          <Fingerprint class="w-4 h-4 text-blue-400" />
        </div>
        <div class="min-w-0">
          <h2 class="text-base font-semibold text-white leading-tight">当前 MachineGuid</h2>
        </div>
      </div>
      <div class="flex items-center gap-1.5 shrink-0">
        <Button
          variant="outline"
          size="sm"
          :disabled="!currentGuid || operationBusy"
          class="shrink-0"
          @click="copyGuid"
        >
          <Copy class="w-3.5 h-3.5" />
          复制
        </Button>
        <Button
          variant="outline"
          size="sm"
          :disabled="isLoading"
          class="shrink-0"
          @click="refresh"
        >
          <RefreshCw class="w-3.5 h-3.5" :class="{ 'animate-spin': isLoading }" />
          刷新
        </Button>
      </div>
    </div>

    <div class="code-block rounded-xl px-3 py-2">
      <div v-if="isLoading && !currentGuid" class="py-2">
        <div class="h-6 w-full rounded bg-slate-700/50 animate-pulse" />
      </div>

      <div v-else-if="!currentGuid && error" class="flex items-start gap-2 py-1.5 text-red-300 text-xs">
        <AlertCircle class="w-4 h-4 shrink-0 mt-0.5" />
        <span class="break-words">{{ error }}</span>
      </div>

      <div v-else-if="currentGuid" class="space-y-1 min-w-0">
        <div class="flex flex-wrap items-center justify-between gap-x-3 gap-y-1 min-w-0">
          <code class="text-blue-400 text-[13px] xl:text-sm font-mono whitespace-nowrap min-w-0">{{ currentGuid }}</code>
          <div class="flex items-center gap-1.5 text-[11px] text-slate-400 min-w-0">
            <Database class="w-3 h-3 shrink-0" />
            <span :title="source">来源：{{ source || 'HKLM Cryptography' }}</span>
          </div>
        </div>
        <p v-if="error" class="text-[11px] text-amber-200 leading-snug break-words">
          本次刷新未成功：{{ error }}（上方为最近已知值）
        </p>
      </div>

      <div v-else class="py-3 text-center text-xs text-slate-400">无法读取机器码，请点击「刷新」重试</div>
    </div>
  </section>
</template>

<script setup lang="ts">
import { storeToRefs } from 'pinia';
import { Fingerprint, RefreshCw, Copy, AlertCircle, Database } from 'lucide-vue-next';
import { useMachineIdStore, useToastStore } from '@stores';
import Button from '@components/ui/Button.vue';

const machineIdStore = useMachineIdStore();
const toastStore = useToastStore();

const { currentGuid, source, isLoading, operationBusy, error } = storeToRefs(machineIdStore);

async function refresh() {
  const result = await machineIdStore.readMachineId();
  if (result.success) {
    toastStore.showToast('当前机器码已重新读取', { type: 'success', title: '刷新完成' });
  } else {
    toastStore.showToast(result.error || '无法读取机器码', { type: 'warning', title: '刷新未完成' });
  }
}

async function copyGuid() {
  const ok = await machineIdStore.copyToClipboard();
  if (ok) {
    toastStore.showToast('MachineGuid 已复制到剪贴板', { type: 'success' });
  } else {
    toastStore.showToast('无法访问剪贴板，请手动复制', { type: 'error' });
  }
}
</script>
