/**
 * 前端通用工具。随机 GUID 只由 Rust 后端使用操作系统 CSPRNG 生成，
 * 前端不再保留可被误用为后备生成路径的 generateGuid。
 */

import { type ClassValue, clsx } from 'clsx';
import { twMerge } from 'tailwind-merge';

export { normalizeCommandError, type NormalizedCommandError } from './error';

export const ZERO_GUID = '00000000-0000-0000-0000-000000000000';
export const MAX_GUID = 'FFFFFFFF-FFFF-FFFF-FFFF-FFFFFFFFFFFF';

/** 合并 Tailwind CSS 类名。 */
export function cn(...inputs: ClassValue[]): string {
  return twMerge(clsx(inputs));
}

/**
 * 36 位 GUID 格式预检。最终判定与持久化始终由 Rust 核心完成。
 */
export function isValidGuid(guid: string): boolean {
  return /^[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}$/.test(guid);
}

/**
 * 与后端前置预检对齐的自定义替换预检：
 * 排除格式错误、全 0、全 F 以及与当前机器码相同（忽略大小写）。
 * 返回 null 表示通过预检。
 */
export function getGuidValidationError(guid: string, currentGuid?: string): string | null {
  if (!guid) {
    return '请输入新的 36 位 MachineGuid';
  }
  if (!isValidGuid(guid)) {
    if (guid.length !== 36) {
      return `长度错误：当前 ${guid.length} 位，需要 36 位`;
    }
    return '格式错误：应由十六进制数字和连字符按 8-4-4-4-12 组成';
  }
  const upper = guid.toUpperCase();
  if (upper === ZERO_GUID) {
    return '不能使用全 0 的保留 GUID（00000000-0000-0000-0000-000000000000）';
  }
  if (upper === MAX_GUID) {
    return '不能使用全 F 的保留 GUID（FFFFFFFF-FFFF-FFFF-FFFF-FFFFFFFFFFFF）';
  }
  if (currentGuid && upper === currentGuid.toUpperCase()) {
    return '与当前机器码相同，无需替换';
  }
  return null;
}
