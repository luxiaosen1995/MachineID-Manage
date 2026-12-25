<template>
  <section class="glass-card rounded-2xl p-3 xl:p-4 flex flex-col min-h-0">
    <!-- 标题与数据管理按钮 -->
    <div class="shrink-0 space-y-2.5">
      <div class="flex flex-wrap items-center justify-between gap-2">
        <div class="flex items-center gap-2.5 min-w-0">
          <div class="icon-container w-8 h-8 rounded-lg shrink-0">
            <Archive class="w-4 h-4 text-purple-400" />
          </div>
          <div class="min-w-0">
            <h2 class="text-base font-semibold text-white leading-tight">备份与恢复</h2>
            <p class="text-[11px] text-slate-400 leading-tight mt-0.5">
              回滚点 {{ rollbackCount }} · 快照 {{ backupCount }}
              <span v-if="damagedCount > 0" class="ml-1 text-red-300">（{{ damagedCount }} 条损坏）</span>
            </p>
          </div>
        </div>

        <div class="flex items-center gap-1.5 whitespace-nowrap shrink-0">
          <Button
            variant="outline"
            size="sm"
            class="whitespace-nowrap shrink-0"
            :disabled="globalBusy"
            @click="handleExport"
          >
            导出
          </Button>
          <Button
            variant="outline"
            size="sm"
            class="whitespace-nowrap shrink-0"
            :disabled="globalBusy"
            @click="handleImport"
          >
            导入
          </Button>
          <span class="mx-0.5 h-4 w-px bg-slate-700 shrink-0" aria-hidden="true" />
          <Button
            variant="outline"
            size="sm"
            class="border-red-500/40 text-red-300 hover:bg-red-500/10 hover:border-red-400 hover:text-red-200 whitespace-nowrap shrink-0"
            :disabled="globalBusy || !hasBackups"
            @click="handleClearAll"
          >
            清空
          </Button>
        </div>
      </div>

      <!-- 视图筛选 + 搜索 -->
      <div class="flex flex-wrap items-center gap-2">
        <div class="inline-flex items-center rounded-lg border border-slate-700 bg-slate-900/70 p-0.5 shrink-0" role="group" aria-label="备份视图筛选">
          <button
            v-for="option in filterOptions"
            :key="option.value"
            type="button"
            :aria-pressed="viewMode === option.value"
            class="rounded-md px-2.5 py-1 text-xs font-medium transition-colors whitespace-nowrap focus:outline-none focus-visible:ring-1 focus-visible:ring-blue-400"
            :class="viewMode === option.value ? 'bg-blue-600 text-white' : 'text-slate-300 hover:text-white hover:bg-slate-800'"
            @click="viewMode = option.value"
          >
            {{ option.label }}
          </button>
        </div>

        <div class="flex-1 min-w-[120px]">
          <input
            v-model="keyword"
            type="search"
            placeholder="搜索 GUID 或备注"
            aria-label="搜索备份"
            class="h-8 w-full min-w-0 rounded-lg border border-slate-700 bg-slate-900 px-2.5 text-xs text-white placeholder-slate-500 focus:border-blue-500 focus:outline-none"
          />
        </div>
      </div>
    </div>

    <!-- 备份库加载失败告警卡（绝不伪装成空库） -->
    <div
      v-if="showLoadError"
      role="alert"
      class="mt-3 rounded-xl border border-red-500/40 bg-red-950/25 p-3.5 text-xs"
    >
      <div class="flex items-start gap-2.5">
        <AlertTriangle class="w-4 h-4 text-red-300 shrink-0 mt-0.5" />
        <div class="min-w-0 flex-1 space-y-1.5">
          <p class="text-sm font-semibold text-red-200">备份库加载失败</p>
          <p class="text-red-100/90 break-words">{{ loadError || error }}</p>
          <p class="text-slate-300 leading-relaxed">
            备份数据文件可能损坏、版本不兼容或被其他进程占用。现有记录未被覆盖，请勿盲目清空；建议先导出或联系维护人员检查数据目录。
          </p>
          <div class="pt-1">
            <Button variant="outline" size="sm" :disabled="isLoading" @click="retryLoad">
              <RefreshCw class="w-3.5 h-3.5" :class="{ 'animate-spin': isLoading }" />
              重试加载
            </Button>
          </div>
        </div>
      </div>
    </div>

    <!-- 空态 / 筛选无结果 -->
    <div
      v-else-if="entries.length === 0"
      class="mt-2.5 rounded-xl border border-dashed border-slate-800 py-6 px-3 text-center"
    >
      <template v-if="backupCount > 0">
        <p class="text-xs text-slate-300">没有匹配筛选条件的备份</p>
        <Button variant="ghost" size="sm" class="mt-2" @click="resetFilters">清除筛选条件</Button>
      </template>
      <template v-else>
        <Archive class="w-7 h-7 text-slate-600 mx-auto mb-1.5" />
        <p class="text-slate-300 text-xs font-medium">暂无备份</p>
        <p class="text-slate-500 text-[11px] mt-1">点击“备份机器码”创建经过校验的原始值快照</p>
      </template>
    </div>

    <!-- 回滚点 / 快照列表 -->
    <div
      v-else
      data-testid="backup-list-scroll"
      class="mt-2.5 flex-1 min-h-0 space-y-2 pr-0.5 xl:overflow-y-auto"
    >
      <article
        v-for="entry in entries"
        :key="entry.key"
        data-testid="backup-card"
        class="rounded-xl border p-2.5 sm:p-3 transition-colors"
        :class="[
          allValid(entry) ? 'bg-slate-900/45 border-slate-800 hover:border-slate-600' : 'bg-red-950/15 border-red-500/45',
          selectedBackupId === entry.targetRecord.id ? 'ring-1 ring-blue-500/60' : '',
        ]"
        @click="backupStore.selectBackup(entry.targetRecord.id)"
      >
        <div class="flex flex-wrap items-start justify-between gap-2">
          <div class="min-w-0 flex-1">
            <div class="flex flex-wrap items-center gap-x-2 gap-y-1 min-w-0">
              <template v-if="entry.kind === 'operation' && !entry.isSingleRecord">
                <code class="font-mono text-xs text-slate-300 break-all">{{ entry.fromGuid }}</code>
                <span class="text-slate-500 text-xs">→</span>
                <code class="font-mono text-xs break-all" :class="entry.incomplete || entry.aborted ? 'text-slate-400' : 'font-semibold text-blue-300'">{{ entry.toGuid || '未写入新值' }}</code>
              </template>
              <template v-else>
                <code class="font-mono text-xs font-semibold text-blue-300 break-all">{{ entry.primary.guid }}</code>
              </template>

              <span
                v-if="!allValid(entry)"
                class="rounded border border-red-500/30 bg-red-500/10 px-1.5 py-0.5 text-[10px] text-red-300"
              >
                校验失败 · 不可恢复
              </span>

              <span
                v-if="entry.targetRecord.equalsCurrent"
                class="rounded border border-blue-500/30 bg-blue-500/10 px-1.5 py-0.5 text-[10px] text-blue-300"
              >
                当前值
              </span>
              <span
                v-if="entry.aborted"
                class="rounded border border-amber-500/35 bg-amber-500/10 px-1.5 py-0.5 text-[10px] text-amber-200"
              >
                已中止未写入
              </span>
              <span
                v-else-if="entry.incomplete"
                class="rounded border border-amber-500/30 bg-amber-500/10 px-1.5 py-0.5 text-[10px] text-amber-200"
              >
                未完成操作
              </span>
              <span class="text-xs text-slate-400">
                {{ kindBadge(entry) }}
              </span>
            </div>

            <div class="mt-1 flex flex-wrap items-center gap-x-3 gap-y-0.5 text-[11px] text-slate-400">
              <span class="inline-flex items-center gap-1">
                <Clock class="w-3 h-3 text-slate-500" />
                {{ formatTimestamp(entry.primary.timestamp) }}
              </span>
              <Check v-if="allValid(entry)" class="w-3 h-3 text-emerald-400/85 shrink-0" aria-label="完整性校验正常" />
              <span>{{ registryMetaLabel(entry.targetRecord.registryView, entry.targetRecord.valueType) }}</span>
            </div>

            <div class="mt-1 text-xs">
              <div v-if="editingKey === entry.key" class="space-y-1.5" @click.stop>
                <div class="flex flex-wrap items-center gap-1.5">
                  <input
                    v-model="editingDescription"
                    type="text"
                    maxlength="200"
                    placeholder="输入备注..."
                    aria-label="备注输入框"
                    :disabled="isLoading"
                    class="px-2 py-1 bg-slate-800 border border-slate-600 rounded text-xs text-white placeholder-slate-500 focus:outline-none focus:ring-1 focus:ring-blue-500 w-full max-w-[260px]"
                    @keydown.enter="saveDescription(entry)"
                    @keydown.esc="cancelEdit"
                  />
                  <button
                    type="button"
                    aria-label="保存备注"
                    title="保存备注"
                    :disabled="isLoading"
                    class="h-7 w-7 inline-flex items-center justify-center rounded border border-emerald-500/40 text-emerald-300 hover:bg-emerald-500/15 disabled:opacity-40"
                    @click.stop="saveDescription(entry)"
                  >
                    <Check class="w-3.5 h-3.5" />
                  </button>
                  <button
                    type="button"
                    aria-label="取消编辑"
                    title="取消编辑"
                    class="h-7 w-7 inline-flex items-center justify-center rounded border border-slate-600 text-slate-300 hover:bg-slate-700"
                    @click.stop="cancelEdit"
                  >
                    <X class="w-3.5 h-3.5" />
                  </button>
                </div>
                <p v-if="editError && editErrorKey === entry.key" class="text-xs text-red-300">
                  保存失败：{{ editError }}
                </p>
              </div>
              <span v-else-if="entry.note" class="text-slate-300 break-words">说明：{{ entry.note }}</span>
            </div>

            <p
              v-if="!entry.targetRecord.valid && entry.targetRecord.error"
              class="mt-1 text-xs text-red-300 break-words"
            >
              {{ entry.targetRecord.error }}
            </p>

            <div v-if="entry.kind === 'operation' && entry.post">
              <button
                type="button"
                class="mt-1 text-[11px] text-slate-400 hover:text-blue-300 transition-colors"
                :aria-expanded="expandedKeys.includes(entry.key)"
                @click.stop="toggleExpand(entry.key)"
              >
                {{ expandedKeys.includes(entry.key) ? '收起写后详情' : '展开写后记录详情' }}
              </button>
              <div
                v-if="expandedKeys.includes(entry.key)"
                class="mt-1.5 rounded-lg bg-slate-950/50 border border-slate-800 p-2 text-[11px] space-y-1"
                @click.stop
              >
                <div class="flex flex-wrap items-center gap-2">
                  <span class="text-slate-500">写后快照：</span>
                  <code class="font-mono text-slate-300 break-all">{{ entry.post.guid }}</code>
                </div>
                <div class="text-slate-500">{{ formatTimestamp(entry.post.timestamp) }}</div>
                <p v-if="entry.post.description" class="text-slate-400">备注：{{ entry.post.description }}</p>
                <button
                  type="button"
                  aria-label="复制写后 GUID"
                  class="text-blue-300 hover:text-blue-200"
                  @click.stop="copyGuid(entry.post.guid)"
                >
                  复制写后 GUID
                </button>
              </div>
            </div>
          </div>

          <div class="flex flex-wrap items-center gap-1 shrink-0" @click.stop>
            <span class="inline-flex items-center gap-1.5" :title="restoreHint(entry)">
              <button
                type="button"
                class="inline-flex h-9 items-center gap-1.5 rounded-lg border px-3 text-xs font-medium transition-colors focus:outline-none focus-visible:ring-2 focus-visible:ring-blue-400"
                :class="canRestore(entry)
                  ? 'border-blue-500/50 bg-blue-500/10 text-blue-200 hover:bg-blue-500/20'
                  : 'border-slate-700 bg-slate-800/40 text-slate-500 cursor-not-allowed'"
                :disabled="!canRestore(entry) || globalBusy"
                @click="handleRestore(entry.targetRecord)"
              >
                <RotateCcw class="w-3.5 h-3.5" />
                恢复
              </button>
              <span
                v-if="!canRestore(entry)"
                class="text-xs"
                :class="entry.targetRecord.equalsCurrent ? 'text-slate-400' : 'text-red-300'"
              >
                {{ entry.targetRecord.equalsCurrent ? '当前正在使用' : '不可恢复' }}
              </span>
            </span>

            <button
              type="button"
              aria-label="编辑备注"
              title="编辑备注"
              :disabled="globalBusy"
              class="h-9 w-8 inline-flex items-center justify-center rounded-lg text-slate-400 hover:text-white hover:bg-slate-800 disabled:opacity-40"
              @click="startEdit(entry)"
            >
              <Edit3 class="w-3.5 h-3.5" />
            </button>
            <button
              type="button"
              aria-label="复制 GUID"
              title="复制"
              class="h-9 w-8 inline-flex items-center justify-center rounded-lg text-slate-400 hover:text-white hover:bg-slate-800"
              @click="copyGuid(entry.toGuid || entry.targetRecord.guid)"
            >
              <Copy class="w-3.5 h-3.5" />
            </button>
            <button
              type="button"
              aria-label="删除"
              title="删除"
              :disabled="globalBusy"
              class="ml-2 h-9 w-9 inline-flex items-center justify-center rounded-lg border border-red-500/35 text-red-400 hover:bg-red-500/15 hover:text-red-300 disabled:opacity-40 disabled:cursor-not-allowed"
              @click="handleDelete(entry.targetRecord.id)"
            >
              <Trash2 class="w-3.5 h-3.5" />
            </button>
          </div>
        </div>
      </article>
    </div>

  </section>
</template>

<script setup lang="ts">
import { ref, computed } from 'vue';
import { storeToRefs } from 'pinia';
import {
  Archive,
  Trash2,
  Copy,
  RotateCcw,
  Clock,
  Edit3,
  Check,
  X,
  AlertTriangle,
  RefreshCw,
} from 'lucide-vue-next';
import { open, save } from '@tauri-apps/plugin-dialog';
import { useBackupStore, useDialogStore, useMachineIdStore, useToastStore } from '@stores';
import Button from '@components/ui/Button.vue';
import {
  buildBackupGroups,
  filterBackupGroups,
  formatTimestamp,
  reasonLabel,
  registryMetaLabel,
  type BackupFilterMode,
  type BackupGroup,
} from '@utils/backupGroups';
import type { BackupItem } from '@types';

const backupStore = useBackupStore();
const dialogStore = useDialogStore();
const machineIdStore = useMachineIdStore();
const toastStore = useToastStore();

const { hasBackups, backupCount, selectedBackupId, backups, isLoading, error, loadError } =
  storeToRefs(backupStore);
const { operationBusy } = storeToRefs(machineIdStore);

const viewMode = ref<BackupFilterMode>('rollback');
const keyword = ref('');
const expandedKeys = ref<string[]>([]);

const editingKey = ref<string | null>(null);
const editingRecordId = ref('');
const editingDescription = ref('');
const editError = ref<string | null>(null);
const editErrorKey = ref<string | null>(null);

const filterOptions: Array<{ value: BackupFilterMode; label: string }> = [
  { value: 'rollback', label: '回滚点' },
  { value: 'manual', label: '手动备份' },
  { value: 'all', label: '全部记录' },
];

const globalBusy = computed(() => operationBusy.value || isLoading.value);
const allGroups = computed(() => buildBackupGroups(backups.value));
const rollbackCount = computed(() => allGroups.value.length);
const damagedCount = computed(() => backups.value.filter((b) => !b.valid).length);
const entries = computed(() => filterBackupGroups(allGroups.value, viewMode.value, keyword.value));
const showLoadError = computed(
  () => Boolean(loadError.value) || (Boolean(error.value) && backupCount.value === 0)
);

function allValid(entry: BackupGroup): boolean {
  return entry.records.every((r) => r.valid);
}

function kindBadge(entry: BackupGroup): string {
  if (entry.kind === 'manual') return '手动快照';
  if (entry.kind === 'legacy') return '历史迁移快照';
  if (entry.kind === 'record' || !entry.pre || entry.isSingleRecord) return reasonLabel(entry.primary.reason);
  return entry.pre && entry.pre.reason === 'preRestore' ? '恢复前回滚点' : '替换回滚点';
}

function canRestore(entry: BackupGroup): boolean {
  const target = entry.targetRecord;
  return Boolean(target && target.valid && target.restorable && !target.equalsCurrent);
}

function restoreHint(entry: BackupGroup): string {
  if (!entry.targetRecord.valid || !entry.targetRecord.restorable) {
    return '备份未通过完整性校验，不可恢复';
  }
  if (entry.targetRecord.equalsCurrent) {
    return '该快照与当前注册表原始字节一致，无需恢复';
  }
  if (globalBusy.value) return '正在执行其他操作，请稍候';
  return '按原始内容、类型和注册表视图恢复到写前快照 ' + entry.targetRecord.id;
}

async function retryLoad() {
  await backupStore.loadBackups();
}

function resetFilters() {
  viewMode.value = 'rollback';
  keyword.value = '';
}

function toggleExpand(key: string) {
  if (expandedKeys.value.includes(key)) {
    expandedKeys.value = expandedKeys.value.filter((k) => k !== key);
  } else {
    expandedKeys.value = [...expandedKeys.value, key];
  }
}

function startEdit(entry: BackupGroup) {
  editingKey.value = entry.key;
  editingRecordId.value = entry.targetRecord.id;
  editingDescription.value = entry.targetRecord.description || '';
  editError.value = null;
  editErrorKey.value = null;
}

function cancelEdit() {
  editingKey.value = null;
  editingRecordId.value = '';
  editingDescription.value = '';
  editError.value = null;
  editErrorKey.value = null;
}

async function saveDescription(entry: BackupGroup) {
  const description = editingDescription.value.trim() || undefined;
  const result = await backupStore.updateBackupDescription(editingRecordId.value, description);
  if (result.success) {
    toastStore.showToast('备注已保存，快照原始内容与校验和未变', { type: 'success' });
    cancelEdit();
  } else {
    editError.value = result.error || '更新备注失败';
    editErrorKey.value = entry.key;
  }
}

async function copyGuid(guid: string) {
  const success = await backupStore.copyBackupGuid(guid);
  if (success) {
    toastStore.showToast('快照 GUID 已复制到剪贴板', { type: 'success' });
  } else {
    toastStore.showToast('无法访问剪贴板，请手动复制', { type: 'error' });
  }
}

async function handleRestore(backup: BackupItem) {
  if (!backup.valid || !backup.restorable) {
    await dialogStore.showError('不能恢复', '该备份未通过完整性校验，请从另一份有效备份恢复');
    return;
  }
  if (backup.equalsCurrent) {
    toastStore.showToast('该快照的原始字节已经是当前机器码，无需恢复', { type: 'info' });
    return;
  }

  const currentNow = machineIdStore.currentGuid || '未知';
  const confirmed = await dialogStore.showConfirm({
    title: '确认恢复原始快照',
    message: [
      '当前值：' + currentNow,
      '将恢复为：' + backup.guid,
      '',
      '恢复前会再次保存并校验当前机器码快照，写入后立即读回核对。第三方应用授权缓存不在此恢复范围内。',
      '若当前为普通权限，确认后将弹出一次系统 UAC 授权。',
    ].join('\n'),
    confirmText: '确认恢复',
    cancelText: '取消',
    variant: 'default',
    type: 'restore',
  });
  if (!confirmed) return;

  const result = await backupStore.restoreBackup(backup.id);
  if (result.success) {
    await machineIdStore.readMachineId();
    toastStore.showToast(result.message || 'MachineGuid 已按原始快照恢复', {
      type: 'success',
      title: '恢复成功',
    });
    if (result.warnings?.length) {
      toastStore.showToast(result.warnings.join('\n'), { type: 'warning', title: '后续记录提醒' });
    }
  } else if (result.code === 'elevationCancelled') {
    toastStore.showToast('已取消 UAC 授权，未执行恢复', { type: 'info' });
  } else if (result.status === 'rolledBack') {
    await dialogStore.showError(
      '恢复未生效，原值已确认',
      result.message || result.error || '写入校验失败，已确认当前 MachineGuid 未改变。'
    );
  } else if (result.status === 'inconsistent') {
    await machineIdStore.checkRecovery();
    await dialogStore.showError(
      '状态不一致，请立即处理',
      (result.message || result.error || '回滚未成功。') + '\n\n上方常驻恢复卡片已保留现场信息，可核对后执行「恢复到写前快照」。'
    );
  } else {
    await dialogStore.showError('恢复失败', result.error || '恢复过程中发生错误');
  }
}

async function handleDelete(id: string) {
  if (globalBusy.value) return;
  const target = backups.value.find((item) => item.id === id);
  const isLastSafety =
    !!target &&
    target.valid &&
    target.equalsCurrent &&
    backups.value.filter((item) => item.id !== id && item.valid && item.guid === target.guid).length === 0;
  const confirmed = await dialogStore.showConfirm({
    title: isLastSafety ? '删除最后一份当前机器码备份？' : '确认删除备份',
    message: isLastSafety
      ? '该备份是当前机器码最后一份可恢复快照。删除后将失去工具内的回滚点，建议先导出备份。确定仍要删除吗？'
      : '确定要删除该备份吗？此操作不可撤销；建议先确认它不属于仍需保留的回滚点。',
    confirmText: isLastSafety ? '仍然删除' : '删除',
    cancelText: '取消',
    variant: 'destructive',
    type: 'delete',
  });
  if (!confirmed) return;
  const result = await backupStore.deleteBackup(id, isLastSafety);
  if (result.success) {
    toastStore.showToast('备份快照已删除', { type: 'success' });
  } else {
    await dialogStore.showError('删除失败', result.error || '删除过程中发生错误');
  }
}

async function handleClearAll() {
  if (globalBusy.value) return;
  const hasValid = backups.value.some((item) => item.valid);
  const confirmed = await dialogStore.showConfirm({
    title: '确认清空所有备份',
    message: '当前共有 ' + backupCount.value + ' 条快照记录。清空将删除全部快照与回滚点，之后无法在工具内恢复；建议先导出备份文件。\n\n确定继续吗？',
    confirmText: '确认清空',
    cancelText: '取消',
    variant: 'destructive',
    type: 'delete',
  });
  if (!confirmed) return;
  const result = await backupStore.clearAllBackups(hasValid);
  if (result.success) {
    toastStore.showToast('所有备份快照已清空', { type: 'success' });
  } else {
    await dialogStore.showError('清空失败', result.error || '清空过程中发生错误');
  }
}

async function handleExport() {
  if (globalBusy.value) return;
  const path = await save({
    defaultPath: 'MachineID-Manage-backups-' + new Date().toISOString().slice(0, 10) + '.json',
    filters: [{ name: 'MachineID-Manage 备份', extensions: ['json'] }],
  });
  if (!path) return;
  const result = await backupStore.exportBackups(path);
  if (result.success && result.data) {
    const skipped = result.data.skippedInvalidCount || 0;
    const skipText = skipped > 0 ? '（另跳过 ' + skipped + ' 条损坏记录）' : '';
    toastStore.showToast(
      '已导出 ' + result.data.count + ' 条有效备份' + skipText + '。\nSHA-256: ' + result.data.sha256,
      { type: 'success', title: '导出完成', durationMs: 4500 }
    );
  } else {
    await dialogStore.showError('导出失败', result.error || '无法导出备份');
  }
}

async function handleImport() {
  if (globalBusy.value) return;
  const selected = await open({
    multiple: false,
    filters: [{ name: 'MachineID-Manage 备份', extensions: ['json'] }],
  });
  const path = Array.isArray(selected) ? selected[0] : selected;
  if (!path) return;
  const result = await backupStore.importBackups(path);
  if (result.success && result.data) {
    toastStore.showToast(
      '新增 ' + result.data.imported + ' 条，已存在跳过 ' + result.data.skipped + ' 条。导入不会自动写入注册表。',
      { type: 'success', title: '导入完成' }
    );
  } else {
    const isConflict = result.code === 'importConflict';
    await dialogStore.showError(
      isConflict ? '导入记录冲突' : '导入失败',
      result.error || '备份文件无效或已损坏'
    );
  }
}
</script>
