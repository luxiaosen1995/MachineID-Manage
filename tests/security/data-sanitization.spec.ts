/**
 * 数据脱敏回归门禁。
 * 这里验证的是仓库和打包输入不会包含真实机器码备份；不是“只打警告然后通过”。
 */
import { describe, it, expect } from 'vitest';
import { execFileSync } from 'node:child_process';
import { existsSync, readFileSync } from 'node:fs';
import { join, resolve } from 'node:path';

const projectRoot = resolve(__dirname, '../..');

describe('仓库与打包输入的数据脱敏', () => {
  it('工作树中不存在机器码备份文件', () => {
    expect(existsSync(join(projectRoot, 'src-tauri', 'backups.json'))).toBe(false);
    expect(existsSync(join(projectRoot, 'src-tauri', '.data', 'backups.json'))).toBe(false);
  });

  it('Git 跟踪列表不包含任何备份库或操作日志', () => {
    const tracked = execFileSync('git', ['ls-files'], { cwd: projectRoot, encoding: 'utf8' })
      .split(/\r?\n/)
      .filter(Boolean);
    const sensitive = tracked.filter((path) =>
      /(^|\/)(backups\.json|operation\.json|recovery-report\.json|machine-id)(\.bak)?$/.test(path)
    );
    expect(sensitive).toEqual([]);
  });

  it('.gitignore 仍忽略运行时数据，作为防线之一', () => {
    const gitignore = readFileSync(join(projectRoot, '.gitignore'), 'utf8');
    for (const pattern of ['src-tauri/backups.json', 'dist/', 'target/', 'test-results/']) {
      expect(gitignore).toContain(pattern);
    }
  });

  it('普通安装的备份目录解析为当前用户 LOCALAPPDATA，不再跟随安装目录', () => {
    const storage = readFileSync(
      join(projectRoot, 'src-tauri', 'src', 'storage.rs'),
      'utf8'
    );
    const rootFn = storage.slice(
      storage.indexOf('pub fn default_data_root'),
      storage.indexOf('pub fn atomic_write')
    );
    expect(rootFn).toContain('LOCALAPPDATA');
    expect(rootFn).toContain('MachineID-Manage');
    expect(rootFn).toContain('portable.mode');
    expect(rootFn).not.toContain('current_exe().parent().unwrap().join(".data")');
  });
});
