/**
 * 统一解析 Tauri command reject 载荷：兼容 v3.1 结构化 CommandError 与旧版字符串。
 */
export interface NormalizedCommandError {
  code: string;
  message: string;
  status: string | null;
  currentGuid: string | null;
}

export function normalizeCommandError(
  err: unknown,
  fallback = '操作失败，请重试'
): NormalizedCommandError {
  if (typeof err === 'string') {
    const trimmed = err.trim();
    if (!trimmed) {
      return { code: 'unknown', message: fallback, status: null, currentGuid: null };
    }
    if (trimmed.startsWith('{')) {
      try {
        const parsed: unknown = JSON.parse(trimmed);
        if (parsed && typeof parsed === 'object') {
          return normalizeCommandError(parsed, fallback);
        }
      } catch {
        // Not a JSON payload; treat as plain message below.
      }
    }
    return { code: 'unknown', message: trimmed, status: null, currentGuid: null };
  }

  if (err instanceof Error) {
    const extra = err as Error & { code?: unknown; status?: unknown; currentGuid?: unknown };
    return {
      code: typeof extra.code === 'string' && extra.code.trim() ? extra.code : 'unknown',
      message: err.message && err.message.trim() ? err.message : fallback,
      status: typeof extra.status === 'string' && extra.status ? extra.status : null,
      currentGuid: typeof extra.currentGuid === 'string' && extra.currentGuid ? extra.currentGuid : null,
    };
  }

  if (err && typeof err === 'object') {
    const rec = err as Record<string, unknown>;
    const code = typeof rec.code === 'string' && rec.code.trim() ? rec.code.trim() : 'unknown';
    const message =
      typeof rec.message === 'string' && rec.message.trim()
        ? rec.message
        : typeof rec.error === 'string' && rec.error.trim()
          ? rec.error
          : fallback;
    return {
      code,
      message,
      status: typeof rec.status === 'string' && rec.status ? rec.status : null,
      currentGuid: typeof rec.currentGuid === 'string' && rec.currentGuid ? rec.currentGuid : null,
    };
  }

  return { code: 'unknown', message: fallback, status: null, currentGuid: null };
}
