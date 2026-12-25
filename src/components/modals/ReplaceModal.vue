<template>
  <BaseDialog
    :open="replaceModalVisible"
    title="自定义替换 MachineGuid"
    :busy="isBusy"
    max-width-class="max-w-lg"
    @update:open="onUpdateOpen"
  >
    <template #description>
      写前自动保存并校验当前快照，确认后直接写入并读回核对；第三方授权缓存不在修改范围内。
    </template>

    <div class="space-y-3 pb-1">
      <!-- 新旧值对比 -->
      <div class="rounded-xl border border-slate-700 bg-slate-900/60 p-3 space-y-2 text-xs">
        <div class="flex items-start justify-between gap-3">
          <span class="text-slate-400 shrink-0 pt-0.5">当前值</span>
          <code class="font-mono text-slate-300 text-right break-all min-w-0">{{ currentGuid || '未读取到' }}</code>
        </div>
        <div class="flex items-center gap-2 text-blue-400 text-[11px]">
          <ArrowDown class="w-3 h-3 shrink-0" />
          <span>替换为</span>
        </div>
        <div class="flex items-start justify-between gap-3">
          <span class="text-slate-400 shrink-0 pt-0.5">新值</span>
          <code class="font-mono font-semibold text-right break-all min-w-0" :class="guidInput ? (isValid ? 'text-blue-300' : 'text-slate-400') : 'text-slate-500 font-normal'">{{ formattedGuid || '（待输入）' }}</code>
        </div>
      </div>

      <!-- 输入 -->
      <div>
        <label for="replace-guid-input" class="block text-xs font-medium text-slate-300 mb-1.5">
          新的 MachineGuid
        </label>
        <input
          id="replace-guid-input"
          v-model="guidInput"
          type="text"
          placeholder="粘贴或输入新的 36 位 GUID"
          maxlength="36"
          :disabled="isBusy"
          class="w-full px-3 py-2 bg-slate-900 border rounded-lg text-white placeholder-slate-500 focus:outline-none focus:ring-2 focus:ring-blue-500 focus:border-transparent font-mono text-sm transition-colors disabled:opacity-60"
          :class="inputBorderClass"
          @input="handleInput"
          @blur="handleBlur"
        />
        <div class="mt-1.5 flex items-start justify-between gap-3 text-xs">
          <p class="min-w-0 leading-snug" :class="hintClass">{{ hintText }}</p>
          <span class="shrink-0 tabular-nums text-slate-500 text-[11px]">{{ guidInput.length }} / 36</span>
        </div>
      </div>

      <!-- 说明 -->
      <div>
        <div class="flex items-center justify-between mb-1.5">
          <label for="replace-desc-input" class="text-xs font-medium text-slate-300">本次说明（可选）</label>
          <span class="text-[11px] text-slate-500 tabular-nums">{{ description.length }} / 200</span>
        </div>
        <input
          id="replace-desc-input"
          v-model="description"
          type="text"
          placeholder="可选：记录本次替换原因"
          maxlength="200"
          :disabled="isBusy"
          class="w-full px-3 py-2 bg-slate-900 border border-slate-700 rounded-lg text-sm text-white placeholder-slate-500 focus:outline-none focus:ring-2 focus:ring-blue-500 disabled:opacity-60"
        />
      </div>

      <!-- 权限与 UAC 提示 -->
      <div
        class="rounded-lg border px-3 py-2 text-xs leading-relaxed flex items-start gap-2"
        :class="hasPermission ? 'border-slate-700 bg-slate-900/40 text-slate-300' : 'border-amber-500/25 bg-amber-500/10 text-amber-200'"
      >
        <ShieldAlert v-if="!hasPermission" class="w-3.5 h-3.5 mt-0.5 shrink-0 text-amber-300" />
        <ShieldCheck v-else class="w-3.5 h-3.5 mt-0.5 shrink-0 text-emerald-400" />
        <span>
          {{
            hasPermission
              ? '已具备管理员权限：确认后直接写入并自动保护当前值，不再弹出 UAC。'
              : '当前为普通权限：确认后将弹出一次系统 UAC 授权，仅需为本次写入授权。'
          }}
        </span>
      </div>

      <!-- 内联结果提示 -->
      <div
        v-if="submitMessage"
        role="status"
        class="rounded-lg border px-3 py-2 text-xs leading-relaxed whitespace-pre-line break-words"
        :class="submitMessageType === 'warning'
          ? 'border-amber-500/30 bg-amber-500/10 text-amber-200'
          : 'border-red-500/30 bg-red-500/10 text-red-200'"
      >
        {{ submitMessage }}
      </div>
    </div>

    <template #footer>
      <Button variant="outline" :disabled="isBusy" @click="close">取消</Button>
      <Button
        variant="default"
        :disabled="!isValid || isBusy"
        :loading="operationBusy"
        @click="handleReplace"
      >
        确认替换
      </Button>
    </template>
  </BaseDialog>
</template>

<script setup lang="ts">
import { ref, computed, watch } from 'vue';
import { storeToRefs } from 'pinia';
import { ArrowDown, ShieldAlert, ShieldCheck } from 'lucide-vue-next';
import { useDialogStore, useMachineIdStore, useToastStore } from '@stores';
import { getGuidValidationError } from '@utils';
import Button from '@components/ui/Button.vue';
import BaseDialog from '@components/ui/BaseDialog.vue';

const dialogStore = useDialogStore();
const machineIdStore = useMachineIdStore();
const toastStore = useToastStore();

const { replaceModalVisible } = storeToRefs(dialogStore);
const { currentGuid, hasPermission, isLoading, operationBusy } = storeToRefs(machineIdStore);

const guidInput = ref('');
const description = ref('');
const isTouched = ref(false);
const submitMessage = ref('');
const submitMessageType = ref<'warning' | 'error'>('error');

// storeToRefs 保证响应式；兼容 isLoading 与新的 operationBusy。
const isBusy = computed(() => operationBusy.value || isLoading.value);
const formattedGuid = computed(() => guidInput.value.toUpperCase());
const guidError = computed(() => getGuidValidationError(guidInput.value, currentGuid.value || undefined));
const isValid = computed(() => guidInput.value.length === 36 && guidError.value === null);

const inputBorderClass = computed(() => {
  if (!guidInput.value || !isTouched.value) return 'border-slate-700';
  if (isValid.value) return 'border-emerald-500/50 focus:ring-emerald-500/40';
  return 'border-red-500/50 focus:ring-red-500/40';
});

const hintText = computed(() => {
  if (!guidInput.value) {
    return '格式示例：8-4-4-4-12 位十六进制（XXXXXXXX-XXXX-XXXX-XXXX-XXXXXXXXXXXX）';
  }
  if (guidError.value) return guidError.value;
  return 'GUID 格式正确，可执行替换';
});

const hintClass = computed(() => {
  if (!guidInput.value) return 'text-slate-400';
  return guidError.value ? 'text-red-300' : 'text-emerald-300';
});

function handleInput(event: Event) {
  const target = event.target as HTMLInputElement;
  const cleaned = target.value.toUpperCase().replace(/[^0-9A-F-]/g, '').slice(0, 36);
  guidInput.value = cleaned;
  target.value = cleaned;
  submitMessage.value = '';
}

function handleBlur() {
  isTouched.value = true;
}

function resetForm() {
  guidInput.value = '';
  description.value = '';
  isTouched.value = false;
  submitMessage.value = '';
}

function close() {
  if (isBusy.value) return;
  resetForm();
  dialogStore.closeReplaceModal();
}

function onUpdateOpen(value: boolean) {
  if (!value) close();
}

async function handleReplace() {
  if (!isValid.value || isBusy.value) return;
  submitMessage.value = '';

  const result = await machineIdStore.writeMachineId(
    formattedGuid.value,
    description.value.trim() || undefined
  );

  if (result.success) {
    resetForm();
    dialogStore.closeReplaceModal();
    toastStore.showToast(result.message || '机器码已成功替换并读回确认', {
      type: 'success',
      title: '替换成功',
    });
    if (result.warnings?.length) {
      toastStore.showToast(result.warnings.join('\n'), { type: 'warning', title: '后续记录提醒' });
    }
    return;
  }

  if (result.code === 'elevationCancelled') {
    submitMessage.value = '已取消 UAC 授权，未执行任何修改；输入已保留，可再次确认重试。';
    toastStore.showToast('已取消管理员授权（UAC），机器码未改动', { type: 'info' });
    return;
  }

  const message = result.error || result.message || '替换过程中发生错误';
  submitMessage.value = message;
  if (result.status === 'rolledBack') {
    submitMessageType.value = 'warning';
    toastStore.showToast(message, { type: 'warning', title: '替换未生效，原值未变' });
  } else {
    submitMessageType.value = 'error';
    if (result.status === 'inconsistent') {
      await machineIdStore.checkRecovery();
      await dialogStore.showError('状态不一致，请立即处理', message);
    }
  }
}

watch(
  replaceModalVisible,
  (visible) => {
    if (visible) resetForm();
  },
  { immediate: true }
);
</script>
