<template>
  <section
    v-if="report && (report.status === 'inconsistent' || report.status === 'interrupted')"
    class="rounded-2xl border border-red-500/45 bg-red-950/30 p-3 sm:p-3.5 text-xs"
    aria-label="未决恢复告警"
  >
    <div class="flex flex-wrap items-start justify-between gap-3">
      <div class="min-w-0 flex-1">
        <div class="flex items-center gap-2 text-red-200 font-semibold text-sm">
          <Siren class="w-4 h-4 text-red-300 shrink-0" />
          <h2 class="text-sm font-semibold">检测到未完成的机器码写入（{{ report.status === 'interrupted' ? '操作中断' : '状态不一致' }}）</h2>
        </div>
        <p class="mt-1 text-red-100/80 leading-relaxed">
          常规写入已暂时锁定以保护现场。此卡片会常驻保留，关闭窗口或重启应用都不会清除现场信息；请先将当前值恢复到写前快照。
        </p>

        <div class="mt-2.5 grid grid-cols-1 sm:grid-cols-2 xl:grid-cols-4 gap-2">
          <div class="rounded-lg bg-slate-950/50 border border-slate-800 px-2.5 py-1.5 min-w-0">
            <p class="text-slate-400 text-[11px]">写前原值</p>
            <code class="font-mono text-slate-200 break-all block">{{ report.originalGuid }}</code>
          </div>
          <div class="rounded-lg bg-slate-950/50 border border-slate-800 px-2.5 py-1.5 min-w-0">
            <p class="text-slate-400 text-[11px]">目标值</p>
            <code class="font-mono text-slate-200 break-all block">{{ report.targetGuid }}</code>
          </div>
          <div class="rounded-lg bg-slate-950/50 border border-slate-800 px-2.5 py-1.5 min-w-0">
            <p class="text-slate-400 text-[11px]">当前实际值</p>
            <code class="font-mono text-amber-200 break-all block">{{ report.currentGuid || '无法读取或非标准格式' }}</code>
          </div>
          <div class="rounded-lg bg-slate-950/50 border border-slate-800 px-2.5 py-1.5 min-w-0">
            <p class="text-slate-400 text-[11px]">写前快照 ID</p>
            <code class="font-mono text-blue-200 break-all block">{{ report.backupId }}</code>
          </div>
        </div>

        <p v-if="recoverError" class="mt-2 rounded-lg border border-red-500/30 bg-red-500/10 px-2.5 py-1.5 text-red-200 break-words">
          {{ recoverError }}
        </p>
      </div>

      <div class="flex flex-wrap items-center gap-2 shrink-0">
        <Button variant="outline" size="sm" :disabled="operationBusy" @click="copyDiagnostics">
          <Copy class="w-3.5 h-3.5" />
          复制诊断信息
        </Button>
        <Button
          variant="default"
          size="sm"
          class="h-9 px-3"
          :disabled="operationBusy || !report.backupId"
          :loading="operationBusy"
          @click="handleRecover"
        >
          恢复到写前快照
        </Button>
      </div>
    </div>
  </section>
</template>

<script setup lang="ts">
import { computed, ref } from 'vue';
import { storeToRefs } from 'pinia';
import { writeText } from '@tauri-apps/plugin-clipboard-manager';
import { Siren, Copy } from 'lucide-vue-next';
import { useMachineIdStore, useDialogStore, useToastStore } from '@stores';
import Button from '@components/ui/Button.vue';

const machineIdStore = useMachineIdStore();
const dialogStore = useDialogStore();
const toastStore = useToastStore();

const { recoveryReport, operationBusy } = storeToRefs(machineIdStore);
const report = computed(() => recoveryReport.value);
const recoverError = ref('');

async function writeClipboard(text: string): Promise<boolean> {
  try {
    await writeText(text);
    return true;
  } catch {
    try {
      await navigator.clipboard.writeText(text);
      return true;
    } catch {
      return false;
    }
  }
}

async function copyDiagnostics() {
  const r = report.value;
  if (!r) return;
  const detail = [
    'MachineID-Manage 恢复诊断信息',
    `状态：${r.status}（${r.message}）`,
    `操作 ID：${r.operationId} / 类型：${r.kind}`,
    `写前原值：${r.originalGuid}`,
    `目标机器码：${r.targetGuid}`,
    `当前机器码：${r.currentGuid || '无法读取或非标准格式'}`,
    `当前原始字节 HEX：${r.currentRawDataHex || '未知'}`,
    `写前快照 ID：${r.backupId}`,
    `报告时间戳：${r.reportedAt}`,
  ].join('\n');
  const ok = await writeClipboard(detail);
  toastStore.showToast(
    ok ? '完整恢复诊断信息已复制，可发送给维护人员排查' : '无法访问剪贴板，请手动记录写前快照 ID',
    { type: ok ? 'info' : 'warning' }
  );
}

async function handleRecover() {
  const r = report.value;
  if (!r || operationBusy.value) return;
  recoverError.value = '';

  const confirmed = await dialogStore.showConfirm({
    title: '确认恢复到写前快照',
    message: [
      `当前值：${r.currentGuid || '异常原始值（详见诊断信息）'}`,
      `将恢复为（写前快照）：${r.originalGuid}`,
      '',
      '恢复前会先把当前异常原始字节另存为救援快照（rescue-snapshots），再执行带二次校验与读回的安全写入。',
      '普通权限下一步会弹出一次系统 UAC 授权。',
    ].join('\n'),
    confirmText: '确认恢复',
    cancelText: '暂不处理',
    variant: 'default',
    type: 'restore',
  });
  if (!confirmed) return;

  const result = await machineIdStore.recoverFromInconsistent(
    r.backupId,
    r.currentRawDataHex || undefined
  );
  if (result.success) {
    toastStore.showToast(result.message || '已成功恢复到写前快照，现场已解除锁定', {
      type: 'success',
      title: '恢复完成',
    });
    if (result.warnings?.length) {
      toastStore.showToast(result.warnings.join('\n'), { type: 'warning' });
    }
  } else if (result.code === 'elevationCancelled') {
    toastStore.showToast('已取消 UAC 授权，现场未做任何修改，可稍后重试', { type: 'info' });
  } else {
    recoverError.value = result.error || result.message || '恢复未完成，请复制诊断信息后排查';
    toastStore.showToast(recoverError.value, { type: 'error', title: '恢复未完成' });
  }
}
</script>
