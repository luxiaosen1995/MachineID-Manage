<template>
  <section class="glass-card rounded-2xl p-3 xl:p-4">
    <div class="flex items-center gap-2.5 mb-2">
      <div class="icon-container w-8 h-8 rounded-lg shrink-0">
        <Settings class="w-4 h-4 text-purple-400" />
      </div>
      <div>
        <h2 class="text-base font-semibold text-white leading-tight">管理操作</h2>
      </div>
    </div>

    <div class="grid grid-cols-1 sm:grid-cols-3 gap-2">
      <Button
        variant="secondary"
        class="w-full h-9 text-xs px-2"
        :disabled="globalBusy"
        @click="handleBackup"
      >
        <Save class="w-3.5 h-3.5 text-blue-400 shrink-0" />
        <span>备份机器码</span>
      </Button>

      <Button
        variant="default"
        class="w-full h-9 text-xs px-2"
        :disabled="globalBusy || writeLocked"
        :title="writeLocked ? '存在未解决状态不一致，请先处理顶部恢复卡片' : ''"
        @click="handleGenerate"
      >
        <Sparkles class="w-3.5 h-3.5 text-white shrink-0" />
        <span>随机生成</span>
      </Button>

      <Button
        variant="destructive"
        class="w-full h-9 text-xs px-2"
        :disabled="globalBusy || writeLocked"
        :title="writeLocked ? '存在未解决状态不一致，请先处理顶部恢复卡片' : ''"
        @click="handleReplace"
      >
        <Edit3 class="w-3.5 h-3.5 text-white shrink-0" />
        <span>自定义替换</span>
      </Button>
    </div>

    <!-- 紧凑权限提示：权限独立加载态，不随只读刷新闪烁 -->
    <div
      v-if="writeLocked || !hasPermission"
      class="mt-2 flex items-center gap-1.5 rounded-lg bg-amber-500/10 border border-amber-500/25 px-2 py-1 text-[11px] text-amber-200 leading-snug"
    >
      <ShieldAlert class="w-3.5 h-3.5 text-amber-300 shrink-0" />
      <span>{{ writeLocked ? '存在未解决的写入冲突：新替换已暂停，请先处理上方恢复卡。' : '当前为普通权限：可直接使用，写入时会弹一次系统 UAC 授权。' }}</span>
    </div>
    <div
      v-else
      class="mt-2 flex items-center gap-1.5 rounded-lg bg-slate-900/50 border border-slate-800 px-2 py-1 text-[11px] text-slate-300 leading-snug"
    >
      <ShieldCheck class="w-3.5 h-3.5 text-emerald-400 shrink-0" />
      <span>已获取管理员权限，写入与恢复时可直接执行。</span>
    </div>
  </section>
</template>

<script setup lang="ts">
import { computed } from 'vue';
import { storeToRefs } from 'pinia';
import { Settings, Save, Sparkles, Edit3, ShieldAlert, ShieldCheck } from 'lucide-vue-next';
import { useMachineIdStore, useBackupStore, useDialogStore, useToastStore } from '@stores';
import Button from '@components/ui/Button.vue';

const machineIdStore = useMachineIdStore();
const backupStore = useBackupStore();
const dialogStore = useDialogStore();
const toastStore = useToastStore();

const { hasPermission, operationBusy, isLoading: readLoading, recoveryReport } = storeToRefs(machineIdStore);
const writeLocked = computed(() => recoveryReport.value?.status === 'inconsistent');
const { isLoading: backupLoading } = storeToRefs(backupStore);

const globalBusy = computed(
  () => operationBusy.value || backupLoading.value || readLoading.value
);

async function handleBackup() {
  if (globalBusy.value) return;
  // 不再预填“手动备份”文字，由操作来源标签表达类型；后端传 null。
  const result = await backupStore.createBackup(undefined);
  if (result.success) {
    toastStore.showToast(`已保存当前机器码原始快照：${result.data?.guid || ''}`, {
      type: 'success',
      title: '备份成功',
    });
  } else if (result.code === 'elevationCancelled') {
    toastStore.showToast('已取消授权，未创建备份', { type: 'info' });
  } else {
    await dialogStore.showError('备份失败', result.error || '备份过程中发生错误');
  }
}

function handleGenerate() {
  if (globalBusy.value || writeLocked.value) return;
  dialogStore.openGenerateModal();
}

function handleReplace() {
  if (globalBusy.value || writeLocked.value) return;
  dialogStore.openReplaceModal();
}
</script>
