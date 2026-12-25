import { describe, expect, it } from 'vitest';
import { buildBackupGroups, filterBackupGroups, sortBackupsDesc, registryMetaLabel } from '@/utils/backupGroups';
import type { BackupItem } from '@types';

const A = '550E8400-E29B-41D4-A716-446655440000';
const B = '12345678-1234-4234-8234-123456789012';
const C = '11111111-2222-4333-8444-555555555555';

function item(overrides: Partial<BackupItem> = {}): BackupItem {
  return {
    id: 'op_pre',
    operationId: 'op',
    guid: A,
    source: 'HKLM\\SOFTWARE\\Microsoft\\Cryptography',
    timestamp: 1700000000,
    reason: 'preReplace',
    registryPath: 'SOFTWARE\\Microsoft\\Cryptography',
    registryView: 'registry64',
    valueType: 1,
    rawDataHex: '00',
    sha256: 'abc',
    appVersion: '3.0.1',
    valid: true,
    restorable: true,
    equalsCurrent: false,
    ...overrides,
  };
}

describe('backupGroups pure view model', () => {
  it('groups operationId into one group with pre/post and uses operationNote over pre.description', () => {
    const groups = buildBackupGroups([
      item({ id: 'op_pre', timestamp: 100, description: '写前旧备注' }),
      item({ id: 'op_post', timestamp: 101, reason: 'postReplace', guid: B, operationNote: '换机说明' }),
    ]);
    expect(groups).toHaveLength(1);
    const g = groups[0];
    expect(g.pre?.id).toBe('op_pre');
    expect(g.post?.id).toBe('op_post');
    expect(g.targetRecord.id).toBe('op_pre');
    expect(g.note).toBe('换机说明');
    expect(g.fromGuid).toBe(A);
    expect(g.toGuid).toBe(B);
    expect(g.incomplete).toBe(false);
    expect(g.aborted).toBe(false);
  });

  it('falls back to pre.description when operationNote absent and marks missing post incomplete or aborted', () => {
    const incomplete = buildBackupGroups([
      item({ id: 'p1', operationId: 'op1', timestamp: 100, description: '回滚前说明' }),
    ]);
    expect(incomplete[0].incomplete).toBe(true);
    expect(incomplete[0].aborted).toBe(false);
    expect(incomplete[0].note).toBe('回滚前说明');
    expect(incomplete[0].targetRecord.id).toBe('p1');

    const aborted = buildBackupGroups([
      item({ id: 'p2', operationId: 'op2', timestamp: 200, aborted: true, description: undefined }),
    ]);
    expect(aborted[0].aborted).toBe(true);
    expect(aborted[0].incomplete).toBe(true);
  });

  it('keeps legacy_import records in independent groups and manual backups as standalone snapshots', () => {
    const groups = buildBackupGroups([
      item({ id: 'leg1', operationId: 'legacy_import', reason: 'manual', timestamp: 300, guid: A }),
      item({ id: 'leg2', operationId: 'legacy_import', reason: 'manual', timestamp: 200, guid: B }),
      item({ id: 'm1', operationId: 'manual_1', reason: 'manual', timestamp: 400, guid: C, description: '手动说明' }),
    ]);
    expect(groups).toHaveLength(3);
    const legacyGroups = groups.filter((g) => g.kind === 'legacy');
    expect(legacyGroups).toHaveLength(2);
    expect(legacyGroups.every((g) => !g.incomplete)).toBe(true);
    const manual = groups.find((g) => g.kind === 'manual')!;
    expect(manual.targetRecord.id).toBe('m1');
    expect(manual.note).toBe('手动说明');
    // newest first
    expect(groups[0].targetRecord.id).toBe('m1');
  });

  it('rollback view collapses post into group, manual view filters manual, all view expands flat records, search matches guid or note', () => {
    const groups = buildBackupGroups([
      item({ id: 'op_pre', operationId: 'op', timestamp: 100, guid: A }),
      item({ id: 'op_post', operationId: 'op', timestamp: 101, guid: B, reason: 'postReplace' }),
      item({ id: 'man', operationId: 'm', timestamp: 200, guid: C, reason: 'manual', description: '装机快照' }),
    ]);

    const rollback = filterBackupGroups(groups, 'rollback');
    expect(rollback).toHaveLength(2);
    expect(rollback.some((g) => g.post?.id === 'op_post')).toBe(true);

    const manualOnly = filterBackupGroups(groups, 'manual');
    expect(manualOnly).toHaveLength(1);
    expect(manualOnly[0].targetRecord.id).toBe('man');

    const all = filterBackupGroups(groups, 'all');
    expect(all).toHaveLength(3);
    expect(all.map((g) => g.targetRecord.id).sort()).toEqual(['man', 'op_post', 'op_pre'].sort());

    expect(filterBackupGroups(groups, 'rollback', '装机')).toHaveLength(1);
    expect(filterBackupGroups(groups, 'rollback', A.toLowerCase())).toHaveLength(1);
    expect(filterBackupGroups(groups, 'rollback', '不存在的词')).toHaveLength(0);
  });

  it('sorts backups descending by (timestamp, id) consistently and formats registry metadata', () => {
    const sorted = sortBackupsDesc([
      item({ id: 'a', timestamp: 100 }),
      item({ id: 'b', timestamp: 200 }),
      item({ id: 'c', timestamp: 200 }),
    ]);
    expect(sorted.map((x) => x.id)).toEqual(['c', 'b', 'a']);
    expect(registryMetaLabel('registry64', 1)).toBe('64 位视图 · REG_SZ');
    expect(registryMetaLabel('registry32', 1)).toContain('32 位视图');
    expect(registryMetaLabel('registry64', 4)).toContain('REG_DWORD');
  });
});

describe('orphan post snapshot without matching pre', () => {
  it('is treated as a single snapshot row (not an X→X rollback pair) and targets itself', () => {
    const groups = buildBackupGroups([
      item({ id: 'orphan_post', operationId: 'orphan_op', timestamp: 1700000600, reason: 'postReplace', guid: B }),
    ]);
    expect(groups).toHaveLength(1);
    expect(groups[0].isSingleRecord).toBe(true);
    expect(groups[0].toGuid).toBeUndefined();
    expect(groups[0].incomplete).toBe(false);
    expect(groups[0].targetRecord.id).toBe('orphan_post');
  });
});
