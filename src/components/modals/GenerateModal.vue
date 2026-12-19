<template>
  <Teleport to="body">
    <Transition name="fade">
      <div
        v-if="generateModalVisible"
        class="fixed inset-0 z-50 flex items-center justify-center p-4 bg-black/60 backdrop-blur-sm"
        @click="close"
      >
        <Transition name="scale">
          <div
            v-if="generateModalVisible"
            class="bg-slate-800 border border-slate-700 rounded-xl p-6 max-w-lg w-full shadow-2xl"
            @click.stop
          >
            <!-- 头部 -->
            <div class="flex items-center justify-between mb-4">
              <div class="flex items-center gap-3">
                <div class="w-10 h-10 rounded-full bg-purple-500/20 flex items-center justify-center">
                  <Sparkles class="w-5 h-5 text-purple-400" />
                </div>
                <div>
                  <h3 class="text-lg font-semibold text-white">随机生成 MachineGuid</h3>
                  <p class="text-sm text-slate-400">生成全新的随机机器码</p>
                </div>
              </div>
              <button
                class="text-slate-400 hover:text-white transition-colors"
                aria-label="关闭"
                @click="close"
              >
                <X class="w-5 h-5" />
              </button>
            </div>

            <!-- 警告提示 -->
            <div class="p-3 bg-amber-500/10 border border-amber-500/30 rounded-lg mb-4">
              <p class="text-sm text-amber-400 flex items-center gap-2">
                <AlertTriangle class="w-4 h-4" />
                生成前将自动备份当前机器码
              </p>
            </div>

            <div class="space-y-4">
              <!-- 生成的 GUID -->
              <div>
                <label class="block text-sm font-medium text-slate-300 mb-2">
                  新生成的 MachineGuid
                </label>
                <div class="flex items-center gap-2">
                  <code class="flex-1 px-3 py-2 bg-slate-900 border border-slate-700 rounded-lg text-purple-400 font-mono break-all">
                    {{ generatedGuid || '正在向后端申请预览…' }}
                  </code>
                  <Button variant="outline" size="icon" @click="regenerate" title="重新生成" :disabled="isLoading || isPreviewLoading">
                    <RefreshCw class="w-4 h-4" />
                  </Button>
                </div>
                <p v-if="previewError" class="mt-2 text-xs text-red-400">{{ previewError }}</p>
              </div>

              <!-- 描述输入 -->
              <div>
                <label class="block text-sm font-medium text-slate-300 mb-2">
                  描述 (可选)
                </label>
                <input
                  v-model="description"
                  type="text"
                  placeholder="随机生成的新机器码"
                  class="w-full px-3 py-2 bg-slate-900 border border-slate-700 rounded-lg text-white placeholder-slate-500 focus:outline-none focus:ring-2 focus:ring-blue-500 focus:border-transparent"
                />
              </div>
            </div>

            <!-- 按钮 -->
            <div class="flex justify-end gap-3 mt-6">
              <Button variant="outline" @click="close">
                取消
              </Button>
              <Button
                variant="destructive"
                :disabled="isLoading || isPreviewLoading || !previewId || !generatedGuid"
                :loading="isLoading"
                @click="handleGenerate"
              >
                确认替换
              </Button>
            </div>
          </div>
        </Transition>
      </div>
    </Transition>
  </Teleport>
</template>

<script setup lang="ts">
import { ref, watch } from 'vue';
import { storeToRefs } from 'pinia';
import { X, AlertTriangle, RefreshCw, Sparkles } from 'lucide-vue-next';
import { useDialogStore, useMachineIdStore } from '@stores';
import Button from '@components/ui/Button.vue';

const dialogStore = useDialogStore();
const machineIdStore = useMachineIdStore();

const { generateModalVisible } = storeToRefs(dialogStore);
const { isLoading, currentGuid } = storeToRefs(machineIdStore);

const generatedGuid = ref('');
const previewId = ref('');
const description = ref('');
const isPreviewLoading = ref(false);
const previewError = ref('');

// 当对话框打开时从后端获取预览 GUID
watch(() => generateModalVisible.value, async (visible) => {
  if (visible) {
    await refreshPreviewGuid();
    description.value = '';
  }
});

// 从后端获取预览 GUID，确保预览值和实际替换值一致
async function refreshPreviewGuid() {
  isPreviewLoading.value = true;
  previewError.value = '';
  generatedGuid.value = '';
  previewId.value = '';
  try {
    const result = await machineIdStore.previewRandomGuid();
    if (result.success && result.data) {
      previewId.value = result.data.previewId;
      generatedGuid.value = result.data.guid;
    } else {
      previewError.value = result.error || '后端未能生成安全预览，请重试';
    }
  } finally {
    isPreviewLoading.value = false;
  }
}

function regenerate() {
  void refreshPreviewGuid();
}

function close() {
  dialogStore.closeGenerateModal();
}

async function handleGenerate() {
  const confirmed = await dialogStore.showConfirm({
    title: '最终确认',
    message: `当前机器码：${currentGuid.value || '未知'}\n新机器码：${generatedGuid.value}\n\n确认后会先保存并校验当前原始值，再写入并读回验证；失败时将自动回滚。`,
    confirmText: '确认替换',
    cancelText: '取消',
    variant: 'destructive',
    type: 'warning',
  });

  if (confirmed) {
    // 只提交后端签发的一次性预览 ID；实际写入值取自后端保存的预览。
    const result = await machineIdStore.generateRandomMachineId(description.value, previewId.value);

    if (result.success) {
      close();
      await dialogStore.showSuccess('生成成功', result.message || '新的机器码已生成并替换');
      if (result.warnings?.length) {
        await dialogStore.showWarning('后续记录提醒', result.warnings.join('\n'));
      }
    } else if (result.status === 'rolledBack') {
      await dialogStore.showError(
        '生成未生效，原值已确认',
        result.message || '写入校验失败，但已确认原 MachineGuid 未改变。'
      );
    } else if (result.status === 'inconsistent') {
      await dialogStore.showError(
        '状态不一致，请立即恢复',
        result.message || '回滚未成功，请使用恢复提示中的备份路径处理。'
      );
    } else {
      await dialogStore.showError('生成失败', result.error || '生成过程中发生错误');
    }
  }
}
</script>

<style scoped>
.fade-enter-active,
.fade-leave-active {
  transition: opacity 0.2s ease;
}

.fade-enter-from,
.fade-leave-to {
  opacity: 0;
}

.scale-enter-active,
.scale-leave-active {
  transition: transform 0.2s ease, opacity 0.2s ease;
}

.scale-enter-from,
.scale-leave-to {
  transform: scale(0.95);
  opacity: 0;
}
</style>
