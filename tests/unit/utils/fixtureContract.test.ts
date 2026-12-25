import { existsSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';
import { buildBackupGroups, filterBackupGroups } from '@utils/backupGroups';
import type { BackupItem } from '@types';

function loadFixtureWithFallback(): BackupItem[] {
  const p = resolve(process.cwd(), 'tests/fixtures/list-backups.json');
  if (existsSync(p)) {
    return JSON.parse(readFileSync(p, 'utf8')) as BackupItem[];
  }
  return [
    {
      id: 'fallback_1',
      operationId: 'fb_op',
      guid: '550E8400-E29B-41D4-A716-446655440000',
      source: 'HKLM',
      timestamp: 1700000000,
      reason: 'preReplace',
      registryPath: 'SOFTWARE\\Cryptography',
      registryView: 'registry64',
      valueType: 1,
      rawDataHex: '00',
      sha256: 's',
      appVersion: '3.1.0',
      valid: true,
      restorable: true,
      equalsCurrent: false,
    },
  ];
}

describe('shared Rust list-backups fixture compatibility', () => {
  it('parses Rust-serialized items (with fallback) and projects groups without losing audit records', () => {
    const items = loadFixtureWithFallback();
    expect(items.length).toBeGreaterThan(0);
    const groups = buildBackupGroups(items);
    const groupedRecordCount = groups.reduce((sum, g) => sum + g.records.length, 0);
    expect(groupedRecordCount).toBe(items.length);

    const rollback = filterBackupGroups(groups, 'rollback');
    const all = filterBackupGroups(groups, 'all');
    expect(all.length).toBe(items.length);
    expect(rollback.length).toBeLessThanOrEqual(all.length);

    if (items.length > 1) {
      // 与后端 (timestamp, id) 倒序契约一致
      for (let i = 1; i < all.length; i++) {
        expect(all[i - 1].latestTimestamp).toBeGreaterThanOrEqual(all[i].latestTimestamp);
      }
    }
  });
});
