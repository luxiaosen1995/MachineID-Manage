<template>
  <BaseDialog
    :open="generateModalVisible"
    title="随机生成 MachineGuid"
    :busy="isBusy"
    max-width-class="max-w-lg"
    @update:open="onUpdateOpen"
  >
    <template #description>
      预览值由后端安全随机数生成；写前自动保护当前值，确认提交后才消耗预览码。
    </template>

    <div class="space-y-3 pb-1">
      <!-- 新旧 GUID 对比 -->
      <div class="rounded-xl border border-slate-700 bg-slate-900/60 p-3 space-y-2 text-xs">
        <div class="flex items-start justify-between gap-3">
          <span class="text-slate-400 shrink-0 pt-0.5">当前机器码</span>
          <code class="font-mono text-slate-300 text-right break-all min-w-0">{{ currentGuid || '未读取到' }}</code>
        </div>
        <div class="flex items-center justify-between text-blue-400 text-[11px]">
          <span class="inline-flex items-center gap-1.5">
            <ArrowDown class="w-3 h-3 shrink-0" />
            <span>将替换为（后端预览）</span>
          </span>
          <button
            type="button"
            aria-label="重新生成预览"
            title="重新生成预览"
            :disabled="isBusy || isPreviewLoading"
            class="inline-flex items-center gap-1 rounded-md border border-slate-600 px-2 py-0.5 text-[11px] text-slate-200 hover:bg-slate-800 hover:text-white disabled:opacity-40 disabled:cursor-not-allowed"
            @click="regenerate"
          >
            <RefreshCw class="w-3 h-3" :class="{ 'animate-spin': isPreviewLoading }" />
            换一张
          </button>
        </div>
        <div class="flex items-start justify-between gap-3">
          <span class="text-slate-400 shrink-0 pt-0.5">新机器码</span>
          <code class="font-mono font-semibold text-blue-300 text-right break-all min-w-0 text-xs sm:text-sm">{{ generatedGuid || (isPreviewLoading ? '正在向后端申请预览…' : '暂无可用预览') }}</code>
        </div>
      </div>

      <!-- 有效期倒计时 -->
      <div class="flex items-center justify-between text-xs rounded-lg bg-slate-900/40 border border-slate-800 px-3 py-1.5">
        <span class="text-slate-400">预览有效期</span>
        <span class="font-mono text-slate-200 tabular-nums">{{ countdownText }}</span>
      </div>

      <p v-if="previewError" class="rounded-lg border border-red-500/30 bg-red-500/10 px-3 py-2 text-xs text-red-200">
        {{ previewError }}
      </p>

      <!-- 说明 -->
      <div>
        <div class="flex items-center justify-between mb-1.5">
          <label for="generate-desc-input" class="text-xs font-medium text-slate-300">本次说明（可选）</label>
          <span class="text-[11px] text-slate-500 tabular-nums">{{ description.length }} / 200</span>
        </div>
        <input
          id="generate-desc-input"
          v-model="description"
          type="text"
          placeholder="随机生成的新机器码"
          maxlength="200"
          :disabled="isBusy"
          class="w-full px-3 py-2 bg-slate-900 border border-slate-700 rounded-lg text-sm text-white placeholder-slate-500 focus:outline-none focus:ring-2 focus:ring-blue-500 disabled:opacity-60"
        />
      </div>

      <p class="text-xs leading-relaxed" :class="hasPermission ? 'text-slate-400' : 'text-amber-200'">
        {{
          hasPermission
            ? '下一步直接写入并读回校验，不再弹出确认框。'
            : '当前为普通权限：点「确认替换」后将弹一次系统 UAC；取消 UAC 不会消耗此预览码，可直接重试。'
        }}
      </p>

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
        :disabled="!canSubmit"
        :loading="operationBusy"
        @click="handleGenerate"
      >
        确认替换
      </Button>
    </template>
  </BaseDialog>
</template>

<script setup lang="ts">
import { ref, computed, watch, onUnmounted } from 'vue';
import { storeToRefs } from 'pinia';
import { ArrowDown, RefreshCw } from 'lucide-vue-next';
import { useDialogStore, useMachineIdStore, useToastStore } from '@stores';
import Button from '@components/ui/Button.vue';
import BaseDialog from '@components/ui/BaseDialog.vue';

const dialogStore = useDialogStore();
const machineIdStore = useMachineIdStore();
const toastStore = useToastStore();

const { generateModalVisible } = storeToRefs(dialogStore);
const { isLoading, operationBusy, currentGuid, hasPermission } = storeToRefs(machineIdStore);

const generatedGuid = ref('');
const previewId = ref('');
const previewExpiresAt = ref<number | null>(null);
const description = ref('');
const isPreviewLoading = ref(false);
const previewError = ref('');
const submitMessage = ref('');
const submitMessageType = ref<'warning' | 'error'>('error');
const now = ref(Date.now());
let timer: ReturnType<typeof setInterval> | null = null;

const isBusy = computed(() => operationBusy.value || isLoading.value);
const normalizedExpiresMs = computed(() => {
  if (!previewExpiresAt.value) return null;
  return previewExpiresAt.value < 1e12 ? previewExpiresAt.value * 1000 : previewExpiresAt.value;
});
const remainingSeconds = computed(() => {
  if (!normalizedExpiresMs.value) return null;
  return Math.max(0, Math.ceil((normalizedExpiresMs.value - now.value) / 1000));
});

const countdownText = computed(() => {
  if (isPreviewLoading.value) return '申请中…';
  if (remainingSeconds.value === null) return '--:--';
  if (remainingSeconds.value <= 0) return '已到期，自动刷新中…';
  const mm = String(Math.floor(remainingSeconds.value / 60)).padStart(2, '0');
  const ss = String(remainingSeconds.value % 60).padStart(2, '0');
  return `剩余 ${mm}:${ss}`;
});

const canSubmit = computed(
  () =>
    !isBusy.value &&
    !isPreviewLoading.value &&
    !!previewId.value &&
    !!generatedGuid.value &&
    remainingSeconds.value !== 0
);

function stopTimer() {
  if (timer !== null) {
    clearInterval(timer);
    timer = null;
  }
}

function startTimer() {
  stopTimer();
  now.value = Date.now();
  timer = setInterval(() => {
    now.value = Date.now();
  }, 1000);
}

async function refreshPreviewGuid() {
  if (isPreviewLoading.value) return;
  isPreviewLoading.value = true;
  previewError.value = '';
  generatedGuid.value = '';
  previewId.value = '';
  previewExpiresAt.value = null;
  try {
    const result = await machineIdStore.previewRandomGuid();
    if (result.success && result.data) {
      previewId.value = result.data.previewId;
      generatedGuid.value = result.data.guid;
      previewExpiresAt.value = result.data.expiresAt;
      now.value = Date.now();
    } else {
      previewError.value = result.error || '后端未能生成安全预览，请重试';
    }
  } finally {
    isPreviewLoading.value = false;
  }
}

function regenerate() {
  if (isBusy.value || isPreviewLoading.value) return;
  submitMessage.value = '';
  void refreshPreviewGuid();
}

function close() {
  if (isBusy.value) return;
  dialogStore.closeGenerateModal();
}

function onUpdateOpen(value: boolean) {
  if (!value) close();
}

async function handleGenerate() {
  if (!canSubmit.value) return;
  submitMessage.value = '';
  const submittedPreviewId = previewId.value;

  const result = await machineIdStore.generateRandomMachineId(
    description.value.trim() || undefined,
    submittedPreviewId
  );

  if (result.success) {
    dialogStore.closeGenerateModal();
    toastStore.showToast(result.message || '新的机器码已生成并替换', {
      type: 'success',
      title: '生成成功',
    });
    if (result.warnings?.length) {
      toastStore.showToast(result.warnings.join('\n'), { type: 'warning', title: '后续记录提醒' });
    }
    return;
  }

  if (result.code === 'previewExpired' || result.code === 'previewNotFound') {
    await refreshPreviewGuid();
    toastStore.showToast('原预览已失效，已自动刷新为新预览码，请确认后重试', { type: 'info' });
    return;
  }

  const message = result.error || result.message || '生成过程中发生错误';
  if (result.code === 'elevationCancelled') {
    submitMessage.value = '已取消 UAC 授权，机器码未改动，当前预览码仍可继续使用。';
    toastStore.showToast('已取消管理员授权（UAC），预览码已保留可直接重试', { type: 'info' });
    return;
  }

  submitMessage.value = message;
  if (result.status === 'rolledBack') {
    submitMessageType.value = 'warning';
    toastStore.showToast(message, { type: 'warning', title: '生成未生效，原值未变' });
  } else {
    submitMessageType.value = 'error';
    if (result.status === 'inconsistent') {
      await machineIdStore.checkRecovery();
      await dialogStore.showError('状态不一致，请立即恢复', message);
    }
  }
}

watch(
  generateModalVisible,
  (visible) => {
    if (visible) {
      description.value = '';
      submitMessage.value = '';
      previewError.value = '';
      void refreshPreviewGuid();
      startTimer();
    } else {
      stopTimer();
    }
  },
  { immediate: true }
);

watch(
  () => (remainingSeconds.value === 0 && previewExpiresAt.value !== null ? previewExpiresAt.value : null),
  (expiredAt) => {
    if (expiredAt !== null && generateModalVisible.value && !isPreviewLoading.value && !isBusy.value) {
      void refreshPreviewGuid();
    }
  }
);

onUnmounted(stopTimer);
</script>
