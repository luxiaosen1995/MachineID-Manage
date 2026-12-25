<template>
  <footer class="relative z-20 shrink-0 border-t border-white/5 bg-slate-950/40">
    <div class="w-full max-w-[1600px] mx-auto px-4 lg:px-6 py-1.5 sm:py-2 flex flex-wrap items-center justify-between gap-x-4 gap-y-1 text-[11px] text-slate-400">
      <div class="flex flex-wrap items-center gap-x-2.5 gap-y-0.5 min-w-0">
        <span class="inline-flex items-center gap-1.5 text-slate-300">
          <span class="w-1.5 h-1.5 rounded-full" :class="statusDotClass" />
          {{ statusText }}
        </span>
        <span class="text-slate-700" aria-hidden="true">·</span>
        <span>每次写入前自动保存 MachineGuid 快照（不含系统激活与软件授权数据）</span>
      </div>

      <div class="flex items-center gap-3 shrink-0">
        <span>版本 {{ appVersion }}</span>
        <button
          type="button"
          class="hover:text-slate-100 underline-offset-4 hover:underline transition-colors focus:outline-none focus-visible:ring-1 focus-visible:ring-blue-400 rounded"
          @click="activeInfo = 'help'"
        >
          帮助文档
        </button>
        <button
          type="button"
          class="hover:text-slate-100 underline-offset-4 hover:underline transition-colors focus:outline-none focus-visible:ring-1 focus-visible:ring-blue-400 rounded"
          @click="activeInfo = 'about'"
        >
          关于
        </button>
      </div>
    </div>

    <BaseDialog
      :open="activeInfo !== null"
      :title="infoTitle"
      max-width-class="max-w-lg"
      @update:open="(v: boolean) => { if (!v) activeInfo = null; }"
    >
      <template #description>{{ infoDescription }}</template>
      <template #footer>
        <Button variant="outline" @click="activeInfo = null">关闭</Button>
      </template>
    </BaseDialog>
  </footer>
</template>

<script setup lang="ts">
import { computed, ref } from 'vue';
import { storeToRefs } from 'pinia';
import { useMachineIdStore } from '@stores';
import BaseDialog from '@components/ui/BaseDialog.vue';
import Button from '@components/ui/Button.vue';

const machineIdStore = useMachineIdStore();
const { appVersion, operationBusy, isLoading: readLoading, currentGuid, error, recoveryReport } = storeToRefs(machineIdStore);
const writeLocked = computed(() => recoveryReport.value?.status === 'inconsistent');

const activeInfo = ref<'help' | 'about' | null>(null);

const statusText = computed(() => {
  if (operationBusy.value) return '写入处理中';
  if (writeLocked.value) return '写入已锁定';
  if (error.value && !currentGuid.value) return '读取异常';
  if (readLoading.value) return '读取中';
  if (currentGuid.value) return '就绪';
  return '初始化中';
});

const statusDotClass = computed(() => {
  if (operationBusy.value || readLoading.value) return 'bg-blue-400 animate-pulse';
  if (writeLocked.value) return 'bg-red-400';
  if (error.value && !currentGuid.value) return 'bg-red-400';
  if (currentGuid.value) return 'bg-emerald-400';
  return 'bg-slate-500';
});

const infoTitle = computed(() => (activeInfo.value === 'help' ? '使用帮助' : '关于 MachineID-Manage'));
const infoDescription = computed(() =>
  activeInfo.value === 'help'
    ? [
        '1. 当前 MachineGuid 卡可查看注册表来源并一键复制；刷新仅重新读取，不修改系统。',
        '2. 手动备份保存当前原始快照；随机生成与自定义替换均在弹窗内一次确认，写入前自动保存写前快照。',
        '3. 普通权限下写入/恢复时会弹一次系统 UAC 授权；取消授权不会修改机器码。',
        '4. 备份列表默认按回滚点分组，可在「回滚点 / 手动备份 / 全部记录」间切换或搜索备注。',
        '5. 若出现「状态不一致」常驻恢复卡，请核对信息后点「恢复到写前快照」完成人工授权恢复。',
      ].join('\n')
    : [
        'MachineID-Manage：面向 Windows 的 MachineGuid 管理与回滚工具。',
        '当前版本：' + (appVersion.value || '未知') + '\n事务与存储契约版本：v3.1。',
        '备份包含注册表原始字节、值类型与 HMAC 校验，恢复按原始字节还原；备份文件与授权缓存请分开保管。',
      ].join('\n\n')
);
</script>
