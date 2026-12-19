import { defineStore } from 'pinia';
import { ref, computed } from 'vue';
import { invoke } from '@tauri-apps/api/core';
import { format } from 'date-fns';
import { zhCN } from 'date-fns/locale';
import type {
  BackupItem,
  ExportResult,
  ImportResult,
  OperationResult,
  TransactionOutcome,
} from '../types/index';

export const useBackupStore = defineStore('backup', () => {
  const backups = ref<BackupItem[]>([]);
  const isLoading = ref(false);
  const error = ref<string | null>(null);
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

  function messageOf(caught: unknown, fallback: string): string {
    if (caught instanceof Error && caught.message) return caught.message;
    if (typeof caught === 'string' && caught) return caught;
    return fallback;
  }

  async function loadBackups(): Promise<OperationResult<BackupItem[]>> {
    isLoading.value = true;
    error.value = null;
    try {
      const result = await invoke<{
        success: boolean;
        backups: BackupItem[];
        count: number;
      }>('list_backups');
      backups.value = result.backups;
      if (selectedBackupId.value && !backups.value.some((item) => item.id === selectedBackupId.value)) {
        selectedBackupId.value = null;
      }
      return { success: true, data: backups.value };
    } catch (caught) {
      error.value = messageOf(caught, '加载备份失败');
      return { success: false, error: error.value };
    } finally {
      isLoading.value = false;
    }
  }

  async function createBackup(description?: string): Promise<OperationResult<BackupItem>> {
    isLoading.value = true;
    error.value = null;
    try {
      const result = await invoke<{ success: boolean; backup: BackupItem }>(
        'backup_machine_guid',
        { description: description || null }
      );
      backups.value.unshift(result.backup);
      return { success: true, data: result.backup, message: '备份成功' };
    } catch (caught) {
      error.value = messageOf(caught, '备份失败');
      return { success: false, error: error.value };
    } finally {
      isLoading.value = false;
    }
  }

  async function deleteBackup(
    id: string,
    confirmLast = false
  ): Promise<OperationResult<void>> {
    isLoading.value = true;
    error.value = null;
    try {
      await invoke('delete_backup_by_id', { id, confirmLast });
      backups.value = backups.value.filter((item) => item.id !== id);
      if (selectedBackupId.value === id) selectedBackupId.value = null;
      return { success: true, message: '备份已删除' };
    } catch (caught) {
      error.value = messageOf(caught, '删除备份失败');
      return { success: false, error: error.value };
    } finally {
      isLoading.value = false;
    }
  }

  async function clearAllBackups(confirmLast = false): Promise<OperationResult<void>> {
    isLoading.value = true;
    error.value = null;
    try {
      await invoke('clear_all_backups', { confirmLast });
      backups.value = [];
      selectedBackupId.value = null;
      return { success: true, message: '所有备份已删除' };
    } catch (caught) {
      error.value = messageOf(caught, '清空备份失败');
      return { success: false, error: error.value };
    } finally {
      isLoading.value = false;
    }
  }

  async function restoreBackup(id: string): Promise<OperationResult<TransactionOutcome>> {
    isLoading.value = true;
    error.value = null;
    try {
      const outcome = await invoke<TransactionOutcome>('restore_backup_by_id_command', { id });
      if (outcome.success) {
        await loadBackups();
        return {
          success: true,
          data: outcome,
          message: outcome.message,
          status: outcome.status,
          warnings: outcome.warnings,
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
      error.value = messageOf(caught, '恢复备份失败');
      return { success: false, error: error.value };
    } finally {
      isLoading.value = false;
    }
  }

  async function updateBackupDescription(
    id: string,
    description?: string
  ): Promise<OperationResult<BackupItem>> {
    isLoading.value = true;
    error.value = null;
    try {
      const result = await invoke<{ success: boolean; backup: BackupItem }>(
        'update_backup_description_command',
        { id, description: description || null }
      );
      const index = backups.value.findIndex((item) => item.id === id);
      if (index !== -1) backups.value[index] = result.backup;
      return { success: true, data: result.backup };
    } catch (caught) {
      error.value = messageOf(caught, '更新备份描述失败');
      return { success: false, error: error.value };
    } finally {
      isLoading.value = false;
    }
  }

  function selectBackup(id: string | null): void {
    selectedBackupId.value = id;
  }

  async function copyBackupGuid(guid: string): Promise<boolean> {
    try {
      const { writeText } = await import('@tauri-apps/plugin-clipboard-manager');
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
    try {
      const result = await invoke<ExportResult>('export_backups_command', { path });
      return { success: true, data: result };
    } catch (caught) {
      error.value = messageOf(caught, '导出备份失败');
      return { success: false, error: error.value };
    }
  }

  async function importBackups(path: string): Promise<OperationResult<ImportResult>> {
    try {
      const result = await invoke<ImportResult>('import_backups_command', { path });
      await loadBackups();
      return { success: true, data: result };
    } catch (caught) {
      error.value = messageOf(caught, '导入备份失败');
      return { success: false, error: error.value };
    }
  }

  return {
    backups,
    isLoading,
    error,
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
