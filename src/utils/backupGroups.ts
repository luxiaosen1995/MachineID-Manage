import { format } from 'date-fns';
import type { BackupItem, BackupReason } from '../types/index';

export type BackupFilterMode = 'rollback' | 'manual' | 'all';

export interface BackupGroup {
  key: string;
  kind: 'operation' | 'manual' | 'legacy' | 'record';
  records: BackupItem[];
  pre?: BackupItem;
  post?: BackupItem;
  primary: BackupItem;
  targetRecord: BackupItem;
  fromGuid: string;
  toGuid?: string;
  note: string;
  latestTimestamp: number;
  incomplete: boolean;
  aborted: boolean;
  isSingleRecord: boolean;
}

const PRE_REASONS = new Set<BackupReason>(['manual', 'preReplace', 'preRestore']);
const POST_REASONS = new Set<BackupReason>(['postReplace', 'postRestore']);

export function formatTimestamp(timestamp: number): string {
  return format(new Date(timestamp * 1000), 'yyyy-MM-dd HH:mm:ss');
}

export function reasonLabel(reason: BackupReason): string {
  return {
    manual: '手动快照',
    preReplace: '替换前自动',
    postReplace: '替换后记录',
    preRestore: '恢复前自动',
    postRestore: '恢复后记录',
  }[reason];
}

export function registryMetaLabel(view: string, valueType: number): string {
  const viewText =
    view === 'registry64' ? '64 位视图' : view === 'registry32' ? '32 位视图' : view || '默认视图';
  const typeMap: Record<number, string> = {
    1: 'REG_SZ',
    2: 'REG_EXPAND_SZ',
    3: 'REG_BINARY',
    4: 'REG_DWORD',
    7: 'REG_MULTI_SZ',
    11: 'REG_QWORD',
  };
  const typeText = typeMap[valueType] || `值类型 ${valueType}`;
  return `${viewText} · ${typeText}`;
}

function compareDesc(a: BackupItem, b: BackupItem): number {
  if (a.timestamp !== b.timestamp) return b.timestamp - a.timestamp;
  return b.id < a.id ? -1 : b.id > a.id ? 1 : 0;
}

/** 与后端 (timestamp, id) 倒序一致且稳定。 */
export function sortBackupsDesc(items: readonly BackupItem[]): BackupItem[] {
  return [...items].sort(compareDesc);
}

function makeGroup(
  key: string,
  kind: BackupGroup['kind'],
  records: BackupItem[],
  isSingleRecord: boolean
): BackupGroup {
  const sorted = sortBackupsDesc(records);
  const pre = sorted.find((r) => PRE_REASONS.has(r.reason));
  const post = sorted.find((r) => POST_REASONS.has(r.reason));
  // 缺失写前 pre 的孤儿 post 记录按单条快照展示，避免出现「X → X」的自指回滚卡。
  const postOnlySingle = kind === 'operation' && !pre;
  const primary = pre ?? sorted[0];
  const targetRecord = pre ?? primary;
  const opNote = sorted.map((r) => r.operationNote).find((v) => typeof v === 'string' && v.trim());
  const note = (opNote || pre?.description || primary.description || '').toString();
  return {
    key,
    kind,
    records: sorted,
    pre,
    post,
    primary,
    targetRecord,
    fromGuid: (pre ?? primary).guid,
    toGuid: kind === 'operation' && !postOnlySingle ? post?.guid : undefined,
    note,
    latestTimestamp: Math.max(...sorted.map((r) => r.timestamp)),
    incomplete: kind === 'operation' && !postOnlySingle && !post,
    aborted: kind === 'operation' && !postOnlySingle && sorted.some((r) => r.aborted === true),
    isSingleRecord: isSingleRecord || postOnlySingle,
  };
}

/**
 * 分组规则：
 * - 分组键：operationId === 'legacy_import' ? id : operationId
 * - manual 快照始终独立成行；legacy_import 每条独立成组
 * - pre/post 配对；post 收纳在组内详情，不单独占回滚点行
 */
export function buildBackupGroups(items: readonly BackupItem[]): BackupGroup[] {
  const buckets = new Map<string, { kind: BackupGroup['kind']; items: BackupItem[] }>();

  for (const item of items) {
    let key: string;
    let kind: BackupGroup['kind'];
    if (item.operationId === 'legacy_import') {
      key = item.id;
      kind = 'legacy';
    } else if (item.reason === 'manual') {
      key = item.id;
      kind = 'manual';
    } else {
      key = item.operationId;
      kind = 'operation';
    }
    const existing = buckets.get(key);
    if (existing) existing.items.push(item);
    else buckets.set(key, { kind, items: [item] });
  }

  const groups: BackupGroup[] = [];
  for (const [key, bucket] of buckets) {
    groups.push(makeGroup(key, bucket.kind, bucket.items, bucket.kind !== 'operation'));
  }

  return groups.sort(
    (a, b) => b.latestTimestamp - a.latestTimestamp || (b.key < a.key ? -1 : b.key > a.key ? 1 : 0)
  );
}

/**
 * rollback（回滚点）：手动快照 + 操作组（post 折叠在详情）+ legacy 独立快照；
 * manual：仅手动快照；all：平铺全部审计记录（含 post 行）。再按关键词过滤。
 */
export function filterBackupGroups(
  groups: readonly BackupGroup[],
  mode: BackupFilterMode,
  keyword = ''
): BackupGroup[] {
  let entries: BackupGroup[];
  if (mode === 'manual') {
    entries = groups.filter((g) => g.kind === 'manual');
  } else if (mode === 'all') {
    const flatRecords = sortBackupsDesc(groups.flatMap((g) => g.records));
    entries = flatRecords.map((record) => {
      const isPost = POST_REASONS.has(record.reason);
      return {
        key: record.id,
        kind: 'record' as const,
        records: [record],
        pre: isPost ? undefined : record,
        post: isPost ? record : undefined,
        primary: record,
        targetRecord: record,
        fromGuid: record.guid,
        toGuid: undefined,
        note: record.operationNote || record.description || '',
        latestTimestamp: record.timestamp,
        incomplete: false,
        aborted: false,
        isSingleRecord: true,
      };
    });
  } else {
    entries = [...groups];
  }

  const kw = keyword.trim().toLowerCase();
  if (!kw) return entries;
  return entries.filter((entry) =>
    entry.note.toLowerCase().includes(kw) ||
    entry.records.some(
      (r) =>
        r.guid.toLowerCase().includes(kw) ||
        (r.description || '').toLowerCase().includes(kw) ||
        (r.operationNote || '').toLowerCase().includes(kw)
    )
  );
}
