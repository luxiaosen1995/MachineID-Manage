<template>
  <section class="glass-card rounded-2xl p-6 animate-fade-in-up animation-delay-200">
    <div class="flex items-center justify-between mb-5">
      <div class="flex items-center gap-3">
        <div class="icon-container w-10 h-10 rounded-xl">
          <Archive class="w-5 h-5 text-emerald-500" />
        </div>
        <div>
          <h2 class="text-lg font-semibold text-white flex items-center gap-2">
            备份列表
            <span v-if="backupCount > 0" class="px-2 py-0.5 rounded-full bg-slate-700 text-xs text-slate-300">
              {{ backupCount }}
            </span>
          </h2>
          <p class="text-xs text-slate-400">只读历史快照；每次写入前都会重新保存并校验当前原始值</p>
        </div>
      </div>
      <div class="flex items-center gap-1">
        <Button
          v-if="hasBackups"
          variant="ghost"
          size="sm"
          class="text-slate-300 hover:text-white"
          @click="handleExport"
        >
          导出
        </Button>
        <Button
          variant="ghost"
          size="sm"
          class="text-slate-300 hover:text-white"
          @click="handleImport"
        >
          导入
        </Button>
        <Button
          v-if="hasBackups"
          variant="ghost"
          size="sm"
          class="text-red-400 hover:text-red-300 hover:bg-red-500/10 gap-1.5"
          @click="handleClearAll"
        >
          <Trash2 class="w-4 h-4" />
          清空
        </Button>
      </div>
    </div>

    <div v-if="!hasBackups" class="text-center py-12">
      <div class="w-16 h-16 rounded-2xl bg-slate-800/50 flex items-center justify-center mx-auto mb-4">
        <Archive class="w-8 h-8 text-slate-600" />
      </div>
      <p class="text-slate-500 text-sm">暂无备份</p>
      <p class="text-slate-600 text-xs mt-1">点击“备份机器码”创建经过校验的原始值快照</p>
    </div>

    <div v-else class="space-y-3 max-h-[320px] overflow-y-auto pr-1">
      <div
        v-for="(backup, index) in formattedBackups"
        :key="backup.id"
        class="group relative p-4 rounded-xl bg-slate-900/50 border transition-all duration-200 hover:shadow-lg hover:shadow-black/20"
        :class="[
          backup.valid ? 'border-slate-800 hover:border-slate-600' : 'border-red-500/50 bg-red-950/20',
          selectedBackupId === backup.id ? 'outline outline-1 outline-blue-500/60' : '',
        ]"
        :style="{ animationDelay: `${index * 50}ms` }"
        @click="backupStore.selectBackup(backup.id)"
      >
        <div class="flex items-start justify-between gap-4">
          <div class="flex-1 min-w-0">
            <div class="flex items-center gap-2 flex-wrap">
              <code class="text-blue-400 text-sm font-mono block truncate">{{ backup.guid }}</code>
              <span
                class="px-2 py-0.5 rounded-full text-[11px] border"
                :class="backup.valid ? 'text-emerald-400 border-emerald-500/30 bg-emerald-500/10' : 'text-red-400 border-red-500/30 bg-red-500/10'"
              >
                {{ backup.valid ? '校验通过' : '已损坏 / 不可恢复' }}
              </span>
              <span v-if="backup.equalsCurrent" class="px-2 py-0.5 rounded-full text-[11px] border border-blue-500/30 bg-blue-500/10 text-blue-400">
                当前值
              </span>
              <span class="px-2 py-0.5 rounded-full text-[11px] bg-slate-800 text-slate-400">{{ reasonLabel(backup.reason) }}</span>
            </div>
            <div class="mt-2 flex items-center gap-3 text-xs flex-wrap">
              <span class="text-slate-500 flex items-center gap-1">
                <Clock class="w-3 h-3" />
                {{ backup.formattedDate }}
              </span>
              <span class="text-slate-600 font-mono" :title="backup.registryView">{{ backup.registryView }} · {{ backup.valueType }}</span>
              <div v-if="editingBackupId === backup.id" class="flex items-center gap-2 flex-1" @click.stop>
                <input
                  v-model="editingDescription"
                  type="text"
                  maxlength="200"
                  placeholder="输入备注..."
                  class="px-2 py-1 bg-slate-800 border border-slate-600 rounded text-xs text-white placeholder-slate-500 focus:outline-none focus:ring-1 focus:ring-blue-500 w-full max-w-[200px]"
                  @keydown.enter="saveDescription(backup.id)"
                  @keydown.esc="cancelEdit"
                />
                <Button variant="ghost" size="icon" class="h-6 w-6 text-emerald-400" @click.stop="saveDescription(backup.id)" title="保存备注">
                  <Check class="w-3 h-3" />
                </Button>
                <Button variant="ghost" size="icon" class="h-6 w-6 text-slate-400" @click.stop="cancelEdit" title="取消编辑">
                  <X class="w-3 h-3" />
                </Button>
              </div>
              <span v-else-if="backup.description" class="text-slate-400 flex items-center gap-1">
                <FileText class="w-3 h-3" />
                {{ backup.description }}
              </span>
              <span v-else class="text-slate-600 italic">无备注</span>
            </div>
            <p v-if="!backup.valid && backup.error" class="mt-2 text-xs text-red-400">{{ backup.error }}</p>
          </div>

          <div class="flex items-center gap-1 transition-opacity">
            <Button
              variant="ghost"
              size="icon"
              class="h-8 w-8 text-slate-400 hover:text-blue-400 hover:bg-blue-500/10"
              @click.stop="startEdit(backup)"
              title="编辑备注"
            >
              <Edit3 class="w-4 h-4" />
            </Button>
            <Button
              variant="ghost"
              size="icon"
              class="h-8 w-8 text-slate-400 hover:text-white hover:bg-slate-700"
              @click.stop="copyGuid(backup.guid)"
              title="复制"
            >
              <Copy class="w-4 h-4" />
            </Button>
            <Button
              variant="ghost"
              size="icon"
              class="h-8 w-8 text-slate-400 hover:text-blue-400 hover:bg-blue-500/10 disabled:opacity-30"
              :disabled="!backup.restorable || backup.equalsCurrent || isLoading"
              :title="restoreTitle(backup)"
              @click.stop="handleRestore(backup)"
            >
              <RotateCcw class="w-4 h-4" />
            </Button>
            <Button
              variant="ghost"
              size="icon"
              class="h-8 w-8 text-slate-400 hover:text-red-400 hover:bg-red-500/10"
              @click.stop="handleDelete(backup.id)"
              title="删除"
            >
              <Trash2 class="w-4 h-4" />
            </Button>
          </div>
        </div>
      </div>
    </div>
  </section>
</template>

<script setup lang="ts">
import { ref } from 'vue';
import { storeToRefs } from 'pinia';
import { Archive, Trash2, Copy, RotateCcw, Clock, FileText, Edit3, Check, X } from 'lucide-vue-next';
import { open, save } from '@tauri-apps/plugin-dialog';
import { useBackupStore, useDialogStore, useMachineIdStore } from '@stores';
import Button from '@components/ui/Button.vue';
import type { BackupItem, BackupReason } from '@types';

const backupStore = useBackupStore();
const dialogStore = useDialogStore();
const machineIdStore = useMachineIdStore();

const { formattedBackups, hasBackups, backupCount, selectedBackupId, backups, isLoading } = storeToRefs(backupStore);
const { canModify } = storeToRefs(machineIdStore);

const editingBackupId = ref<string | null>(null);
const editingDescription = ref('');

function reasonLabel(reason: BackupReason): string {
  return {
    manual: '手动快照',
    preReplace: '替换前自动',
    postReplace: '替换后记录',
    preRestore: '恢复前自动',
    postRestore: '恢复后记录',
  }[reason];
}

function restoreTitle(backup: BackupItem): string {
  if (!backup.valid || !backup.restorable) return '备份校验失败，不能恢复';
  if (backup.equalsCurrent) return '该快照已是当前机器码';
  return '按原始内容、类型和注册表视图恢复';
}

function startEdit(backup: BackupItem) {
  editingBackupId.value = backup.id;
  editingDescription.value = backup.description || '';
}

function cancelEdit() {
  editingBackupId.value = null;
  editingDescription.value = '';
}

async function saveDescription(id: string) {
  const description = editingDescription.value.trim() || undefined;
  const result = await backupStore.updateBackupDescription(id, description);
  if (result.success) {
    await dialogStore.showSuccess('保存成功', '备份备注已更新，备份原始内容与校验和未变');
  } else {
    await dialogStore.showError('保存失败', result.error || '更新备份备注时发生错误');
  }
  cancelEdit();
}

async function copyGuid(guid: string) {
  const success = await backupStore.copyBackupGuid(guid);
  if (success) {
    await dialogStore.showSuccess('复制成功', 'GUID 已复制到剪贴板');
  } else {
    await dialogStore.showError('复制失败', '无法访问剪贴板');
  }
}

async function handleRestore(backup: BackupItem) {
  if (!canModify.value) {
    const confirmed = await dialogStore.showConfirm({
      title: '需要管理员权限',
      message: '恢复备份需要管理员权限。是否以管理员身份重启程序？',
      confirmText: '是，重启程序',
      cancelText: '取消',
      variant: 'default',
      type: 'permission',
    });
    if (confirmed) {
      const result = await machineIdStore.restartAsAdmin();
      if (!result.success) {
        await dialogStore.showError('重启失败', result.error || '无法以管理员身份重启程序');
      }
    }
    return;
  }

  if (!backup.valid || !backup.restorable) {
    await dialogStore.showError('不能恢复', '该备份未通过完整性校验，请从另一份有效备份恢复');
    return;
  }
  if (backup.equalsCurrent) {
    await dialogStore.showSuccess('无需恢复', '该快照中的机器码已经是当前值');
    return;
  }

  const confirmed = await dialogStore.showConfirm({
    title: '确认恢复原始快照',
    message: `将按原始值、类型和注册表视图恢复：\n${backup.guid}\n\n恢复前会再次保存并校验当前机器码。第三方应用授权或其他缓存不在此恢复范围内。`,
    confirmText: '恢复此快照',
    cancelText: '取消',
    variant: 'destructive',
    type: 'restore',
  });
  if (!confirmed) return;

  const result = await backupStore.restoreBackup(backup.id);
  if (result.success) {
    await machineIdStore.readMachineId();
    await dialogStore.showSuccess('恢复成功', result.message || 'MachineGuid 已按原始值恢复');
    if (result.warnings?.length) {
      await dialogStore.showWarning('后续记录提醒', result.warnings.join('\n'));
    }
  } else if (result.status === 'rolledBack') {
    await dialogStore.showError(
      '恢复未生效，原值已确认',
      result.message || '写入校验失败，已确认当前 MachineGuid 未改变。'
    );
  } else if (result.status === 'inconsistent') {
    await dialogStore.showError(
      '状态不一致，请立即处理',
      result.message || '回滚未成功，请按恢复提示中的备份 ID 使用独立恢复入口。'
    );
  } else {
    await dialogStore.showError('恢复失败', result.error || '恢复过程中发生错误');
  }
}

async function handleDelete(id: string) {
  const target = backups.value.find((item) => item.id === id);
  const isLastSafety =
    !!target &&
    target.valid &&
    target.equalsCurrent &&
    backups.value.filter((item) => item.id !== id && item.valid && item.guid === target.guid).length === 0;
  const confirmed = await dialogStore.showConfirm({
    title: isLastSafety ? '删除最后一份当前机器码备份？' : '确认删除',
    message: isLastSafety
      ? '该备份是当前机器码最后一份可恢复快照。删除后将失去工具内的回滚点，建议先导出备份。确定仍要删除吗？'
      : '确定要删除该备份吗？此操作不可撤销。',
    confirmText: isLastSafety ? '仍然删除' : '删除',
    cancelText: '取消',
    variant: 'destructive',
    type: 'delete',
  });
  if (!confirmed) return;
  const result = await backupStore.deleteBackup(id, isLastSafety);
  if (result.success) {
    await dialogStore.showSuccess('删除成功', '备份已删除');
  } else {
    await dialogStore.showError('删除失败', result.error || '删除过程中发生错误');
  }
}

async function handleClearAll() {
  const hasValid = backups.value.some((item) => item.valid);
  const confirmed = await dialogStore.showConfirm({
    title: '确认清空所有备份',
    message: hasValid
      ? '这将删除全部备份，包括当前机器码最后的安全回滚点。删除后将无法在工具内恢复；建议先导出。确定继续吗？'
      : '确定要清空所有备份记录吗？此操作不可撤销。',
    confirmText: '确认清空',
    cancelText: '取消',
    variant: 'destructive',
    type: 'delete',
  });
  if (!confirmed) return;
  const result = await backupStore.clearAllBackups(hasValid);
  if (result.success) {
    await dialogStore.showSuccess('清空成功', '所有备份已删除');
  } else {
    await dialogStore.showError('清空失败', result.error || '清空过程中发生错误');
  }
}

async function handleExport() {
  const path = await save({
    defaultPath: `MachineID-Manage-backups-${new Date().toISOString().slice(0, 10)}.json`,
    filters: [{ name: 'MachineID-Manage 备份', extensions: ['json'] }],
  });
  if (!path) return;
  const result = await backupStore.exportBackups(path);
  if (result.success && result.data) {
    await dialogStore.showSuccess(
      '导出成功',
      `已导出 ${result.data.count} 条有效备份。\nSHA-256: ${result.data.sha256}`
    );
  } else {
    await dialogStore.showError('导出失败', result.error || '无法导出备份');
  }
}

async function handleImport() {
  const selected = await open({
    multiple: false,
    filters: [{ name: 'MachineID-Manage 备份', extensions: ['json'] }],
  });
  const path = Array.isArray(selected) ? selected[0] : selected;
  if (!path) return;
  const result = await backupStore.importBackups(path);
  if (result.success && result.data) {
    await dialogStore.showSuccess(
      '导入完成',
      `新增 ${result.data.imported} 条，已存在 ${result.data.skipped} 条。导入不会自动写入注册表。`
    );
  } else {
    await dialogStore.showError('导入失败', result.error || '备份文件无效或已损坏');
  }
}
</script>
