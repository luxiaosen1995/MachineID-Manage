/**
 * 前端与 Rust 事务核心共享的协议类型。
 * 所有 Tauri 返回值均为 camelCase；测试夹具直接取自 Rust 序列化结果。
 */

export type AlertType = 'info' | 'success' | 'error' | 'warning' | 'permission';
export type ConfirmType = 'confirm' | 'delete' | 'restore' | 'permission' | 'restart' | 'warning';
export type ToastType = 'info' | 'success' | 'error' | 'warning';

export interface ToastItem {
  id: number;
  type: ToastType;
  title?: string;
  message: string;
}

export interface CommandErrorPayload {
  code: string;
  message: string;
  status?: string | null;
  currentGuid?: string | null;
}

export interface MachineIdInfo {
  guid: string;
  source: string;
}

export type BackupReason = 'manual' | 'preReplace' | 'postReplace' | 'preRestore' | 'postRestore';

export interface BackupRecord {
  id: string;
  operationId: string;
  guid: string;
  source: string;
  timestamp: number;
  reason: BackupReason;
  registryPath: string;
  registryView: string;
  valueType: number;
  rawDataHex: string;
  sha256: string;
  hmacSha256?: string;
  appVersion: string;
}

export interface BackupItem extends BackupRecord {
  description?: string;
  valid: boolean;
  error?: string;
  restorable: boolean;
  equalsCurrent: boolean;
  formattedDate?: string;
  operationNote?: string | null;
  aborted?: boolean;
}

export type TransactionStatus = 'committed' | 'rolledBack' | 'inconsistent' | 'interrupted';

export interface TransactionOutcome {
  success: boolean;
  status: TransactionStatus;
  previousGuid: string;
  newGuid: string;
  currentGuid?: string | null;
  preBackup?: BackupItem;
  postBackup?: BackupItem;
  warnings: string[];
  message: string;
}

export interface RecoveryReport {
  operationId: string;
  kind: 'replace' | 'generate' | 'restore';
  status: TransactionStatus;
  wasInterrupted: boolean;
  originalGuid: string;
  targetGuid: string;
  currentGuid?: string | null;
  currentRawDataHex?: string | null;
  backupId: string;
  message: string;
  reportedAt: number;
}

export interface OperationResult<T = void> {
  success: boolean;
  data?: T;
  error?: string;
  code?: string;
  message?: string;
  status?: TransactionStatus;
  warnings?: string[];
}

export interface PermissionCheckResult {
  hasPermission: boolean;
  checkSuccess: boolean;
  method: string;
  errorType: string | null;
  errorMessage: string | null;
  debugInfo: string | null;
}

export interface DialogConfig {
  title: string;
  message: string;
  confirmText?: string;
  cancelText?: string;
  variant?: 'default' | 'destructive';
  type?: AlertType | ConfirmType;
}

export interface ExportResult {
  success: boolean;
  path: string;
  count: number;
  sha256: string;
  skippedInvalidCount?: number;
}

export interface ImportResult {
  success: boolean;
  path: string;
  imported: number;
  skipped: number;
}
