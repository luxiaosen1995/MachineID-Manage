/**
 * 前端通用工具。随机 GUID 只由 Rust 后端使用操作系统 CSPRNG 生成，
 * 前端不再保留可被误用为后备生成路径的 generateGuid。
 */

import { type ClassValue, clsx } from 'clsx';
import { twMerge } from 'tailwind-merge';

/** 合并 Tailwind CSS 类名。 */
export function cn(...inputs: ClassValue[]): string {
  return twMerge(clsx(inputs));
}

/**
 * 只做用户输入的格式预检。最终判定与持久化始终由 Rust 核心完成：
 * 这里允许 36 位任意十六进制 GUID，不强制 UUID v4，以兼容待恢复的历史值。
 */
export function isValidGuid(guid: string): boolean {
  return /^[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}$/.test(guid);
}
