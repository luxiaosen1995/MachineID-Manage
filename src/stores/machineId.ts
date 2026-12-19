import { defineStore } from 'pinia';
import { computed, ref } from 'vue';
import { invoke } from '@tauri-apps/api/core';
import { writeText } from '@tauri-apps/plugin-clipboard-manager';
import { useBackupStore } from './backup';
import type {
  MachineIdInfo,
  OperationResult,
  PermissionCheckResult,
  RecoveryReport,
  TransactionOutcome,
} from '../types/index';

interface TransactionData {
  previousGuid: string;
  newGuid: string;
}

interface PreviewGuid {
  previewId: string;
  guid: string;
  expiresAt: number;
}

export const useMachineIdStore = defineStore('machineId', () => {
  const currentGuid = ref('');
  const source = ref('');
  const hasPermission = ref(false);
  const permissionMethod = ref('');
  const permissionError = ref<string | null>(null);
  const isLoading = ref(false);
  const error = ref<string | null>(null);
  const lastCheckTime = ref(0);
  const appVersion = ref('');
  const recoveryReport = ref<RecoveryReport | null>(null);

  const canModify = computed(() => hasPermission.value);
  const isPermissionStale = computed(
    () => lastCheckTime.value === 0 || Date.now() - lastCheckTime.value > 5 * 60 * 1000
  );

  async function readMachineId(): Promise<OperationResult<MachineIdInfo>> {
    isLoading.value = true;
    error.value = null;
    try {
      const result = await invoke<{ success: boolean; guid: string; source: string }>(
        'read_machine_id'
      );
      currentGuid.value = result.guid;
      source.value = result.source;
      return { success: true, data: { guid: result.guid, source: result.source } };
    } catch (caught) {
      const message = caught instanceof Error ? caught.message : String(caught);
      error.value = message || '读取机器码失败';
      currentGuid.value = '';
      source.value = '';
      return { success: false, error: error.value };
    } finally {
      isLoading.value = false;
    }
  }

  async function checkPermission(force = false): Promise<OperationResult<PermissionCheckResult>> {
    if (!force && lastCheckTime.value > 0 && Date.now() - lastCheckTime.value <= 5 * 60 * 1000) {
      return {
        success: true,
        data: {
          hasPermission: hasPermission.value,
          checkSuccess: true,
          method: permissionMethod.value,
          errorType: null,
          errorMessage: permissionError.value,
          debugInfo: null,
        },
      };
    }

    isLoading.value = true;
    try {
      const result = await invoke<{
        success: boolean;
        hasPermission: boolean;
        method: string;
        errorType?: string | null;
        errorMessage?: string | null;
        debugInfo?: string | null;
      }>('check_permission_command');
      lastCheckTime.value = Date.now();
      hasPermission.value = result.success && result.hasPermission;
      permissionMethod.value = result.method || 'unknown';
      permissionError.value = result.errorMessage || null;
      return {
        success: result.success,
        error: result.success ? undefined : result.errorMessage || '权限检查失败',
        data: {
          hasPermission: result.hasPermission,
          checkSuccess: result.success,
          method: permissionMethod.value,
          errorType: result.errorType || null,
          errorMessage: permissionError.value,
          debugInfo: result.debugInfo || null,
        },
      };
    } catch (caught) {
      const message = caught instanceof Error ? caught.message : String(caught);
      hasPermission.value = false;
      permissionMethod.value = 'error';
      permissionError.value = message || '权限检查失败';
      return { success: false, error: permissionError.value };
    } finally {
      isLoading.value = false;
    }
  }

  async function refreshPermission(): Promise<OperationResult<PermissionCheckResult>> {
    return checkPermission(true);
  }

  async function acceptTransaction(outcome: TransactionOutcome): Promise<OperationResult<TransactionData>> {
    if (outcome.currentGuid) currentGuid.value = outcome.currentGuid;
    else if (outcome.success && outcome.newGuid) currentGuid.value = outcome.newGuid;

    if (outcome.success) {
      error.value = null;
      try {
        await useBackupStore().loadBackups();
      } catch (caught) {
        outcome.warnings.push(
          `机器码已成功替换，但刷新备份列表失败: ${caught instanceof Error ? caught.message : String(caught)}`
        );
      }
      return {
        success: true,
        data: { previousGuid: outcome.previousGuid, newGuid: outcome.newGuid },
        message: outcome.message,
        status: outcome.status,
        warnings: outcome.warnings,
      };
    }

    error.value = outcome.message || '机器码操作未完成';
    return {
      success: false,
      error: error.value,
      message: outcome.message,
      status: outcome.status,
      warnings: outcome.warnings,
    };
  }

  async function writeMachineId(
    guid: string,
    description?: string
  ): Promise<OperationResult<TransactionData>> {
    isLoading.value = true;
    error.value = null;
    try {
      const outcome = await invoke<TransactionOutcome>('write_machine_guid_command', {
        newGuid: guid,
        description: description || null,
      });
      return await acceptTransaction(outcome);
    } catch (caught) {
      error.value = caught instanceof Error ? caught.message : String(caught) || '写入机器码失败';
      return { success: false, error: error.value };
    } finally {
      isLoading.value = false;
    }
  }

  async function previewRandomGuid(): Promise<OperationResult<PreviewGuid>> {
    try {
      const result = await invoke<PreviewGuid & { success: boolean }>(
        'preview_random_guid_command'
      );
      return {
        success: true,
        data: { previewId: result.previewId, guid: result.guid, expiresAt: result.expiresAt },
      };
    } catch (caught) {
      return {
        success: false,
        error: caught instanceof Error ? caught.message : String(caught) || '生成预览 GUID 失败',
      };
    }
  }

  async function generateRandomMachineId(
    description?: string,
    previewId?: string
  ): Promise<OperationResult<TransactionData>> {
    if (!previewId) {
      return { success: false, error: '随机机器码缺少后端预览，请重新生成' };
    }
    isLoading.value = true;
    error.value = null;
    try {
      const outcome = await invoke<TransactionOutcome>('generate_random_guid_command', {
        description: description || null,
        previewId,
      });
      return await acceptTransaction(outcome);
    } catch (caught) {
      error.value = caught instanceof Error ? caught.message : String(caught) || '生成机器码失败';
      return { success: false, error: error.value };
    } finally {
      isLoading.value = false;
    }
  }

  async function restartAsAdmin(): Promise<OperationResult<void>> {
    try {
      const result = await invoke<{ success: boolean; message: string; error?: string }>(
        'restart_as_admin_command'
      );
      return result.success
        ? { success: true, message: result.message }
        : { success: false, error: result.error || '重启失败' };
    } catch (caught) {
      return { success: false, error: caught instanceof Error ? caught.message : String(caught) };
    }
  }

  async function copyToClipboard(): Promise<boolean> {
    if (!currentGuid.value) return false;
    try {
      await writeText(currentGuid.value);
      return true;
    } catch (caught) {
      console.error('复制失败:', caught);
      return false;
    }
  }

  async function getAppVersion(): Promise<string> {
    try {
      const version = await invoke<string>('get_app_version');
      appVersion.value = version;
      return version;
    } catch {
      appVersion.value = '未知';
      return '未知';
    }
  }

  async function checkRecovery(): Promise<RecoveryReport | null> {
    try {
      const report = await invoke<RecoveryReport | null>('get_recovery_status_command');
      recoveryReport.value = report;
      return report;
    } catch (caught) {
      error.value = caught instanceof Error ? caught.message : String(caught);
      return null;
    }
  }

  async function acknowledgeRecovery(): Promise<void> {
    try {
      await invoke('acknowledge_recovery_command');
    } finally {
      recoveryReport.value = null;
    }
  }

  async function initialize(): Promise<void> {
    await checkPermission(true);
    await readMachineId();
    await getAppVersion();
    await checkRecovery();
  }

  return {
    currentGuid,
    source,
    hasPermission,
    permissionMethod,
    permissionError,
    isLoading,
    error,
    lastCheckTime,
    appVersion,
    recoveryReport,
    canModify,
    isPermissionStale,
    readMachineId,
    checkPermission,
    refreshPermission,
    writeMachineId,
    generateRandomMachineId,
    previewRandomGuid,
    restartAsAdmin,
    copyToClipboard,
    getAppVersion,
    checkRecovery,
    acknowledgeRecovery,
    initialize,
  };
});
