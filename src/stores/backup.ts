import { defineStore } from 'pinia';
import { ref, computed } from 'vue';
import { invoke } from '@tauri-apps/api/core';
import { writeText } from '@tauri-apps/plugin-clipboard-manager';
import { format } from 'date-fns';
import { zhCN } from 'date-fns/locale';
import { normalizeCommandError } from '../utils/error';
import { sortBackupsDesc } from '../utils/backupGroups';
import type {
  BackupItem,
  ExportResult,
  ImportResult,
  OperationResult,
  TransactionOutcome,
  TransactionStatus,
} from '../types/index';

export const useBackupStore = defineStore('backup', () => {
  const backups = ref<BackupItem[]>([]);
  const isLoading = ref(false);
  const error = ref<string | null>(null);
  // 仅记录列表加载失败，供列表区分“数据损坏/加载失败”与“空库”。
  const loadError = ref<string | null>(null);
  const selectedBackupId = ref<string | null>(null);

  const backupCount = computed(() => backups.value.length);
  const hasBackups = computed(() => backups.value.length > 0);
  const selectedBackup = computed(
    () => backups.value.find((backup) => backup.id === selectedBackupId.value) || null
  );
  const formattedBackups = computed(() =>
    backups.value.map((backup) => ({
      ...backup,
      formattedDate: format(new Date(backup.timestamp * 1000), 'yyyy-MM-dd HH:mm:ss', {
        locale: zhCN,
      }),
    }))
  );

  function clearBusyError(): void {
    error.value = null;
  }

  async function loadBackups(): Promise<OperationResult<BackupItem[]>> {
    isLoading.value = true;
    error.value = null;
    loadError.value = null;
    try {
      const result = await invoke<{
        success: boolean;
        backups: BackupItem[];
        count: number;
      }>('list_backups');
      backups.value = sortBackupsDesc(result.backups || []);
      if (selectedBackupId.value && !backups.value.some((item) => item.id === selectedBackupId.value)) {
        selectedBackupId.value = null;
      }
      return { success: true, data: backups.value };
    } catch (caught) {
      const normalized = normalizeCommandError(caught, '加载备份失败');
      error.value = normalized.message || '加载备份失败';
      loadError.value = error.value;
      return { success: false, error: error.value, code: normalized.code };
    } finally {
      isLoading.value = false;
    }
  }

  async function createBackup(description?: string): Promise<OperationResult<BackupItem>> {
    isLoading.value = true;
    clearBusyError();
    try {
      const result = await invoke<{ success: boolean; backup: BackupItem }>(
        'backup_machine_guid',
        { description: description?.trim() ? description.trim() : null }
      );
      backups.value = sortBackupsDesc([result.backup, ...backups.value]);
      return { success: true, data: result.backup, message: '备份成功' };
    } catch (caught) {
      const normalized = normalizeCommandError(caught, '备份失败');
      error.value = normalized.message || '备份失败';
      return { success: false, error: error.value, code: normalized.code };
    } finally {
      isLoading.value = false;
    }
  }

  async function deleteBackup(
    id: string,
    confirmLast = false
  ): Promise<OperationResult<void>> {
    isLoading.value = true;
    clearBusyError();
    try {
      await invoke('delete_backup_by_id', { id, confirmLast });
      backups.value = backups.value.filter((item) => item.id !== id);
      if (selectedBackupId.value === id) selectedBackupId.value = null;
      return { success: true, message: '备份已删除' };
    } catch (caught) {
      const normalized = normalizeCommandError(caught, '删除备份失败');
      error.value = normalized.message || '删除备份失败';
      return { success: false, error: error.value, code: normalized.code };
    } finally {
      isLoading.value = false;
    }
  }

  async function clearAllBackups(confirmLast = false): Promise<OperationResult<void>> {
    isLoading.value = true;
    clearBusyError();
    try {
      await invoke('clear_all_backups', { confirmLast });
      backups.value = [];
      selectedBackupId.value = null;
      return { success: true, message: '所有备份已删除' };
    } catch (caught) {
      const normalized = normalizeCommandError(caught, '清空备份失败');
      error.value = normalized.message || '清空备份失败';
      return { success: false, error: error.value, code: normalized.code };
    } finally {
      isLoading.value = false;
    }
  }

  async function restoreBackup(id: string): Promise<OperationResult<TransactionOutcome>> {
    isLoading.value = true;
    clearBusyError();
    try {
      const outcome = await invoke<TransactionOutcome>('restore_backup_by_id_command', { id });
      if (outcome.success) {
        const loaded = await loadBackups();
        return {
          success: true,
          data: outcome,
          message: outcome.message,
          status: outcome.status,
          warnings: loaded.success
            ? outcome.warnings || []
            : [...(outcome.warnings || []), '恢复后刷新备份列表失败：' + (loaded.error || '未知原因')],
        };
      }
      error.value = outcome.message || '恢复备份失败';
      return {
        success: false,
        error: error.value,
        data: outcome,
        message: outcome.message,
        status: outcome.status,
        warnings: outcome.warnings,
      };
    } catch (caught) {
      const normalized = normalizeCommandError(caught, '恢复备份失败');
      error.value = normalized.message || '恢复备份失败';
      return {
        success: false,
        error: error.value,
        code: normalized.code,
        status: (normalized.status as TransactionStatus | null) || undefined,
      };
    } finally {
      isLoading.value = false;
    }
  }

  async function updateBackupDescription(
    id: string,
    description?: string
  ): Promise<OperationResult<BackupItem>> {
    isLoading.value = true;
    clearBusyError();
    try {
      const result = await invoke<{ success: boolean; backup: BackupItem }>(
        'update_backup_description_command',
        { id, description: description?.trim() ? description.trim() : null }
      );
      const index = backups.value.findIndex((item) => item.id === id);
      if (index !== -1) backups.value[index] = result.backup;
      return { success: true, data: result.backup };
    } catch (caught) {
      const normalized = normalizeCommandError(caught, '更新备份描述失败');
      error.value = normalized.message || '更新备份描述失败';
      return { success: false, error: error.value, code: normalized.code };
    } finally {
      isLoading.value = false;
    }
  }

  function selectBackup(id: string | null): void {
    selectedBackupId.value = id;
  }

  async function copyBackupGuid(guid: string): Promise<boolean> {
    try {
      await writeText(guid);
      return true;
    } catch {
      try {
        await navigator.clipboard.writeText(guid);
        return true;
      } catch {
        return false;
      }
    }
  }

  async function exportBackups(path: string): Promise<OperationResult<ExportResult>> {
    isLoading.value = true;
    clearBusyError();
    try {
      const result = await invoke<ExportResult>('export_backups_command', { path });
      return { success: true, data: result };
    } catch (caught) {
      const normalized = normalizeCommandError(caught, '导出备份失败');
      error.value = normalized.message || '导出备份失败';
      return { success: false, error: error.value, code: normalized.code };
    } finally {
      isLoading.value = false;
    }
  }

  async function importBackups(path: string): Promise<OperationResult<ImportResult>> {
    isLoading.value = true;
    clearBusyError();
    try {
      const result = await invoke<ImportResult>('import_backups_command', { path });
      await loadBackups();
      return { success: true, data: result };
    } catch (caught) {
      const normalized = normalizeCommandError(caught, '导入备份失败');
      const message =
        normalized.code === 'importConflict'
          ? `导入记录冲突：${normalized.message}`
          : normalized.message;
      error.value = message || '导入备份失败';
      return { success: false, error: error.value, code: normalized.code };
    } finally {
      isLoading.value = false;
    }
  }

  return {
    backups,
    isLoading,
    error,
    loadError,
    selectedBackupId,
    backupCount,
    hasBackups,
    selectedBackup,
    formattedBackups,
    loadBackups,
    createBackup,
    deleteBackup,
    clearAllBackups,
    restoreBackup,
    selectBackup,
    copyBackupGuid,
    updateBackupDescription,
    exportBackups,
    importBackups,
  };
});
