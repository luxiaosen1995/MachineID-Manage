import { defineStore } from 'pinia';
import { ref } from 'vue';
import type { DialogConfig } from '../types/index';

type DialogResolve = (value: boolean) => void;
type AlertResolve = () => void;

/**
 * 对话框状态管理。重入 showConfirm/showAlert 会先结算旧 Promise，绝不覆盖 resolver 造成挂起。
 */
export const useDialogStore = defineStore('dialog', () => {
  const confirmVisible = ref(false);
  const confirmConfig = ref<DialogConfig>({
    title: '确认操作',
    message: '确定要执行此操作吗？',
  });
  let confirmResolver: DialogResolve | null = null;

  const alertVisible = ref(false);
  const alertConfig = ref<DialogConfig>({
    title: '提示',
    message: '',
  });
  let alertResolver: AlertResolve | null = null;

  const replaceModalVisible = ref(false);
  const generateModalVisible = ref(false);

  function settleConfirm(value: boolean): void {
    const resolver = confirmResolver;
    confirmResolver = null;
    if (resolver) resolver(value);
  }

  function settleAlert(): void {
    const resolver = alertResolver;
    alertResolver = null;
    if (resolver) resolver();
  }

  function showConfirm(config: DialogConfig): Promise<boolean> {
    // 若已有未关闭的确认框，先将其按取消结算，防止旧 Promise 永久挂起。
    settleConfirm(false);
    return new Promise((resolve) => {
      confirmConfig.value = {
        title: config.title,
        message: config.message,
        confirmText: config.confirmText || '确认',
        cancelText: config.cancelText || '取消',
        variant: config.variant || 'default',
        type: config.type || 'confirm',
      };
      confirmResolver = resolve;
      confirmVisible.value = true;
    });
  }

  function confirm(): void {
    confirmVisible.value = false;
    settleConfirm(true);
  }

  function cancel(): void {
    confirmVisible.value = false;
    settleConfirm(false);
  }

  function showAlert(config: DialogConfig): Promise<void> {
    // 重入时先结算旧提示框。
    settleAlert();
    return new Promise((resolve) => {
      alertConfig.value = {
        title: config.title,
        message: config.message,
        confirmText: config.confirmText || '确定',
        type: config.type || 'info',
      };
      alertResolver = resolve;
      alertVisible.value = true;
    });
  }

  function closeAlert(): void {
    alertVisible.value = false;
    settleAlert();
  }

  function showSuccess(title: string, message: string): Promise<void> {
    return showAlert({ title, message, type: 'success', confirmText: '确定' });
  }

  function showError(title: string, message: string): Promise<void> {
    return showAlert({ title, message, type: 'error', confirmText: '确定' });
  }

  function showWarning(title: string, message: string): Promise<void> {
    return showAlert({ title, message, type: 'warning', confirmText: '确定' });
  }

  function showPermissionAlert(title: string, message: string): Promise<void> {
    return showAlert({ title, message, type: 'permission', confirmText: '确定' });
  }

  function openReplaceModal(): void {
    replaceModalVisible.value = true;
  }

  function closeReplaceModal(): void {
    replaceModalVisible.value = false;
  }

  function openGenerateModal(): void {
    generateModalVisible.value = true;
  }

  function closeGenerateModal(): void {
    generateModalVisible.value = false;
  }

  return {
    confirmVisible,
    confirmConfig,
    alertVisible,
    alertConfig,
    replaceModalVisible,
    generateModalVisible,
    showConfirm,
    confirm,
    cancel,
    showAlert,
    closeAlert,
    showSuccess,
    showError,
    showWarning,
    showPermissionAlert,
    openReplaceModal,
    closeReplaceModal,
    openGenerateModal,
    closeGenerateModal,
  };
});
