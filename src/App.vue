<template>
  <div class="min-h-dvh xl:h-dvh flex flex-col bg-[#070b14] text-foreground xl:overflow-hidden relative animate-fade-in">
    <div class="fixed inset-0 bg-[radial-gradient(ellipse_at_top,_hsl(220_25%_12%)_0%,_hsl(220_25%_7%)_55%,_hsl(220_25%_5%)_100%)] pointer-events-none" />
    <div class="fixed top-0 left-1/2 -translate-x-1/2 w-[720px] h-[300px] bg-[radial-gradient(ellipse_at_center,_hsl(217_91%_60%_/_0.12)_0%,_transparent_70%)] pointer-events-none" />

    <AppHeader class="relative z-10 shrink-0" />

    <main class="relative z-10 flex-1 min-h-0 w-full max-w-[1600px] mx-auto px-4 lg:px-6 py-2 xl:py-3">
      <div class="flex flex-col xl:h-full gap-3 min-h-0">
        <RecoveryAlertCard class="shrink-0" />

        <div class="grid grid-cols-1 xl:grid-cols-12 gap-3 flex-1 min-h-0">
          <div class="xl:col-span-4 flex flex-col gap-3 min-w-0">
            <CurrentMachineId />
            <ActionPanel />
          </div>
          <BackupList class="xl:col-span-8 min-h-0" />
        </div>
      </div>
    </main>

    <AppFooter class="relative z-10 shrink-0" />

    <ReplaceModal />
    <GenerateModal />
    <ConfirmDialog />
    <AlertDialog />
    <ToastHost />
  </div>
</template>

<script setup lang="ts">
import { onMounted, onUnmounted } from 'vue';
import { useMachineIdStore } from '@stores/machineId';
import { useBackupStore } from '@stores/backup';
import { useDialogStore } from '@stores/dialog';
import { useToastStore } from '@stores/toast';
import AppHeader from '@components/layout/AppHeader.vue';
import AppFooter from '@components/layout/AppFooter.vue';
import CurrentMachineId from '@components/features/CurrentMachineId.vue';
import ActionPanel from '@components/features/ActionPanel.vue';
import BackupList from '@components/features/BackupList.vue';
import RecoveryAlertCard from '@components/features/RecoveryAlertCard.vue';
import ReplaceModal from '@components/modals/ReplaceModal.vue';
import GenerateModal from '@components/modals/GenerateModal.vue';
import ConfirmDialog from '@components/ui/ConfirmDialog.vue';
import AlertDialog from '@components/ui/AlertDialog.vue';
import ToastHost from '@components/ui/ToastHost.vue';

const machineIdStore = useMachineIdStore();
const backupStore = useBackupStore();
const dialogStore = useDialogStore();
const toastStore = useToastStore();

function onContextMenu(e: MouseEvent) {
  const target = e.target as HTMLElement | null;
  if (!target) return;
  const isInputElement =
    target.tagName === 'INPUT' || target.tagName === 'TEXTAREA' || target.isContentEditable;
  if (!isInputElement) e.preventDefault();
}

onMounted(async () => {
  document.addEventListener('contextmenu', onContextMenu);

  await machineIdStore.initialize();
  await backupStore.loadBackups();

  const recovery = machineIdStore.recoveryReport;
  if (!recovery) return;

  if (recovery.status === 'inconsistent') return;

  const detail = [
    recovery.message,
    '原机器码：' + recovery.originalGuid,
    '目标机器码：' + recovery.targetGuid,
    '当前机器码：' + (recovery.currentGuid || '无法读取或非标准格式'),
    '写前备份 ID：' + recovery.backupId,
  ].join('\n');

  const title =
    recovery.status === 'committed'
      ? '上次操作已恢复为已提交'
      : recovery.status === 'rolledBack'
        ? '上次操作已确认回滚'
        : '上次操作中断提示';

  const explanation =
    recovery.status === 'committed'
      ? '上一次写入已被读回确认，操作日志已收敛到提交态。确认关闭后将清除此恢复提示记录。'
      : recovery.status === 'rolledBack'
        ? '读回确认原机器码仍在，未留下未知写入状态。确认关闭后将清除此恢复提示记录。'
        : '操作在写入过程中被外部中断，启动核对已完成。确认关闭后将尝试清除此恢复提示记录。';

  await dialogStore.showWarning(title, detail + '\n\n' + explanation);
  const ok = await machineIdStore.acknowledgeRecovery();
  if (!ok) {
    toastStore.showToast(
      '恢复提示记录暂未清除：' + (machineIdStore.recoveryCheckError || '存储占用，已保留记录'),
      { type: 'warning' }
    );
  }
});

onUnmounted(() => {
  document.removeEventListener('contextmenu', onContextMenu);
});
</script>
