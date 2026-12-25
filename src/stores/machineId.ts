import { defineStore } from 'pinia';
import { computed, ref } from 'vue';
import { invoke } from '@tauri-apps/api/core';
import { writeText } from '@tauri-apps/plugin-clipboard-manager';
import { useBackupStore } from './backup';
import { normalizeCommandError } from '../utils/error';
import type {
  MachineIdInfo,
  OperationResult,
  PermissionCheckResult,
  RecoveryReport,
  TransactionOutcome,
  TransactionStatus,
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
  const recoveryCheckError = ref<string | null>(null);

  // 只读刷新加载状态；保留 isLoading 兼容旧引用。
  const isLoading = ref(false);
  // 权限检测独立忙状态，避免权限轮询闪动全局按钮与横幅。
  const permissionLoading = ref(false);
  // 写入/生成/人工恢复统一忙锁，跨组件禁用写按钮防并发。
  const operationBusy = ref(false);

  // error 仅承载 readMachineId 读取失败；写操作失败写入 operationError。
  const error = ref<string | null>(null);
  const operationError = ref<string | null>(null);
  const lastErrorCode = ref<string | null>(null);
  const lastCheckTime = ref(0);
  const appVersion = ref('');
  const recoveryReport = ref<RecoveryReport | null>(null);

  const canModify = computed(() => hasPermission.value);
  const isBusy = computed(() => operationBusy.value || isLoading.value);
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
      const normalized = normalizeCommandError(caught, '读取机器码失败');
      error.value = normalized.message || '读取机器码失败';
      // 保留已知的 currentGuid 与 source，不因临时读失败清空正确值。
      return { success: false, error: error.value, code: normalized.code };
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

    permissionLoading.value = true;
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
      const normalized = normalizeCommandError(caught, '权限检查失败');
      hasPermission.value = false;
      permissionMethod.value = 'error';
      permissionError.value = normalized.message || '权限检查失败';
      return { success: false, error: permissionError.value, code: normalized.code };
    } finally {
      permissionLoading.value = false;
    }
  }

  async function refreshPermission(): Promise<OperationResult<PermissionCheckResult>> {
    return checkPermission(true);
  }

  async function acceptTransaction(outcome: TransactionOutcome): Promise<OperationResult<TransactionData>> {
    if (outcome.currentGuid) currentGuid.value = outcome.currentGuid;
    else if (outcome.success && outcome.newGuid) currentGuid.value = outcome.newGuid;

    const warnings = [...(outcome.warnings || [])];
    if (outcome.success) {
      operationError.value = null;
      lastErrorCode.value = null;
      try {
        const loaded = await useBackupStore().loadBackups();
        if (!loaded.success) {
          warnings.push(`机器码写入已生效，但刷新备份列表失败: ${loaded.error || '未知错误'}`);
        }
      } catch (caught) {
        warnings.push(
          `机器码写入已生效，但刷新备份列表失败: ${normalizeCommandError(caught).message}`
        );
      }
      return {
        success: true,
        data: { previousGuid: outcome.previousGuid, newGuid: outcome.newGuid },
        message: outcome.message,
        status: outcome.status,
        warnings,
      };
    }

    operationError.value = outcome.message || '机器码操作未完成';
    lastErrorCode.value = outcome.status || null;
    return {
      success: false,
      error: outcome.message || '机器码操作未完成',
      code: outcome.status,
      message: outcome.message,
      status: outcome.status,
      warnings,
    };
  }

  async function writeMachineId(
    guid: string,
    description?: string
  ): Promise<OperationResult<TransactionData>> {
    if (operationBusy.value) {
      return { success: false, error: '已有写入操作正在进行，请稍候', code: 'operationBusy' };
    }
    operationBusy.value = true;
    operationError.value = null;
    lastErrorCode.value = null;
    try {
      const outcome = await invoke<TransactionOutcome>('write_machine_guid_command', {
        newGuid: guid,
        description: description?.trim() ? description.trim() : null,
      });
      return await acceptTransaction(outcome);
    } catch (caught) {
      const normalized = normalizeCommandError(caught, '写入机器码失败');
      operationError.value = normalized.message;
      lastErrorCode.value = normalized.code;
      if (normalized.currentGuid) currentGuid.value = normalized.currentGuid;
      return {
        success: false,
        error: normalized.message,
        code: normalized.code,
        status: (normalized.status as TransactionStatus | null) || undefined,
      };
    } finally {
      operationBusy.value = false;
    }
  }

  async function previewRandomGuid(): Promise<OperationResult<PreviewGuid>> {
    try {
      const result = await invoke<PreviewGuid & { success: boolean }>('preview_random_guid_command');
      return {
        success: true,
        data: { previewId: result.previewId, guid: result.guid, expiresAt: result.expiresAt },
      };
    } catch (caught) {
      const normalized = normalizeCommandError(caught, '生成预览 GUID 失败');
      return { success: false, error: normalized.message, code: normalized.code };
    }
  }

  async function generateRandomMachineId(
    description?: string,
    previewId?: string
  ): Promise<OperationResult<TransactionData>> {
    if (!previewId) {
      return { success: false, error: '随机机器码缺少后端预览，请重新生成', code: 'previewNotFound' };
    }
    if (operationBusy.value) {
      return { success: false, error: '已有写入操作正在进行，请稍候', code: 'operationBusy' };
    }
    operationBusy.value = true;
    operationError.value = null;
    lastErrorCode.value = null;
    try {
      const outcome = await invoke<TransactionOutcome>('generate_random_guid_command', {
        description: description?.trim() ? description.trim() : null,
        previewId,
      });
      return await acceptTransaction(outcome);
    } catch (caught) {
      const normalized = normalizeCommandError(caught, '生成机器码失败');
      operationError.value = normalized.message;
      lastErrorCode.value = normalized.code;
      if (normalized.currentGuid) currentGuid.value = normalized.currentGuid;
      return {
        success: false,
        error: normalized.message,
        code: normalized.code,
        status: (normalized.status as TransactionStatus | null) || undefined,
      };
    } finally {
      operationBusy.value = false;
    }
  }

  async function recoverFromInconsistent(
    backupId: string,
    expectedCurrentHex?: string | null
  ): Promise<OperationResult<TransactionData>> {
    if (operationBusy.value) {
      return { success: false, error: '已有写入操作正在进行，请稍候', code: 'operationBusy' };
    }
    operationBusy.value = true;
    operationError.value = null;
    lastErrorCode.value = null;
    try {
      const outcome = await invoke<TransactionOutcome>('recover_from_inconsistent_command', {
        backupId,
        expectedCurrentHex: expectedCurrentHex ?? null,
      });
      const result = await acceptTransaction(outcome);
      if (result.success) {
        await readMachineId();
        recoveryReport.value = null;
      }
      return result;
    } catch (caught) {
      const normalized = normalizeCommandError(caught, '人工恢复失败');
      operationError.value = normalized.message;
      lastErrorCode.value = normalized.code;
      return {
        success: false,
        error: normalized.message,
        code: normalized.code,
        status: (normalized.status as TransactionStatus | null) || undefined,
      };
    } finally {
      operationBusy.value = false;
    }
  }

  async function copyToClipboard(): Promise<boolean> {
    if (!currentGuid.value) return false;
    try {
      await writeText(currentGuid.value);
      return true;
    } catch {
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
      recoveryCheckError.value = null;
      return report;
    } catch (caught) {
      recoveryCheckError.value = normalizeCommandError(caught, '检查恢复状态失败').message;
      return null;
    }
  }

  async function acknowledgeRecovery(): Promise<boolean> {
    try {
      await invoke('acknowledge_recovery_command');
      recoveryReport.value = null;
      recoveryCheckError.value = null;
      return true;
    } catch (caught) {
      recoveryCheckError.value = normalizeCommandError(caught, '清除恢复报告失败').message;
      return false;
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
    permissionLoading,
    operationBusy,
    isBusy,
    error,
    operationError,
    lastErrorCode,
    lastCheckTime,
    appVersion,
    recoveryReport,
    recoveryCheckError,
    canModify,
    isPermissionStale,
    readMachineId,
    checkPermission,
    refreshPermission,
    writeMachineId,
    generateRandomMachineId,
    previewRandomGuid,
    recoverFromInconsistent,
    copyToClipboard,
    getAppVersion,
    checkRecovery,
    acknowledgeRecovery,
    initialize,
  };
});
