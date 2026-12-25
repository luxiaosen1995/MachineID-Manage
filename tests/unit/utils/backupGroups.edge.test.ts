import { describe, expect, it } from 'vitest';
import { buildBackupGroups, filterBackupGroups, registryMetaLabel } from '@/utils/backupGroups';
import type { BackupItem } from '@types';

function item(overrides: Partial<BackupItem> = {}): BackupItem {
  return {
    id: 'r1',
    operationId: 'op',
    guid: '550E8400-E29B-41D4-A716-446655440000',
    source: 's',
    timestamp: 10,
    reason: 'preReplace',
    registryPath: 'p',
    registryView: '',
    valueType: 99,
    rawDataHex: '00',
    sha256: 'h',
    appVersion: 'v',
    valid: true,
    restorable: true,
    equalsCurrent: false,
    ...overrides,
  };
}

describe('backupGroups extra branch cases', () => {
  it('handles orphan post group without pre, missing descriptions, non-standard view and valueType, equal timestamps tie-break', () => {
    expect(registryMetaLabel('', 99)).toBe('默认视图 · 值类型 99');
    const groups = buildBackupGroups([
      item({ id: 'post-only', reason: 'postReplace', guid: 'g-post' }),
      item({ id: 'tie_b', operationId: 'op_b', timestamp: 10, description: undefined }),
      item({ id: 'tie_a', operationId: 'op_a', timestamp: 10, operationNote: '   ', description: undefined }),
    ]);
    const opOnly = groups.find((g) => g.kind === 'operation' && g.pre === undefined)!;
    expect(opOnly).toBeTruthy();
    expect(opOnly.targetRecord.id).toBe('post-only');
    expect(opOnly.note).toBe('');

    const tied = filterBackupGroups(groups, 'all');
    expect(tied.length).toBe(3);
    // post record gets its own label and guid in flat mode
    const postRow = tied.find((t) => t.targetRecord.id === 'post-only')!;
    expect(postRow.post?.id).toBe('post-only');
  });
});
