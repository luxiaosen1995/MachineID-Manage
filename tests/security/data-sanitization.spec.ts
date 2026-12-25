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

  it('Git 跟踪列表不包含任何备份库、密钥、操作日志或注册表导出', () => {
    const tracked = execFileSync('git', ['ls-files'], { cwd: projectRoot, encoding: 'utf8' })
      .split(/\r?\n/)
      .filter(Boolean);
    const sensitive = tracked.filter((path) =>
      /(^|\/)(backups\.json|operation\.json|operation\.lock|recovery-report\.json|integrity\.key|portable\.mode|machine-id)(\.bak)?$/.test(path)
      || /\.reg$/i.test(path)
      || /(^|\/)\.(data|audit)(\/|$)/.test(path)
      || /(^|\/)(helper-requests|rescue-snapshots)(\/|$)/.test(path)
    );
    expect(sensitive).toEqual([]);
  });

  it('.gitignore 在任意层级忽略运行时数据、密钥与本地审计目录', () => {
    const gitignore = readFileSync(join(projectRoot, '.gitignore'), 'utf8');
    for (const pattern of ['src-tauri/backups.json', 'dist/', 'target/', 'test-results/']) {
      expect(gitignore).toContain(pattern);
    }
    // 以下防线必须写进随仓库分发的 .gitignore，不能只靠本机私有 .git/info/exclude
    for (const required of [
      'backups.json',
      'backups.json.bak',
      'integrity.key',
      'operation.lock',
      'portable.mode',
      '*.reg',
      '.data/',
      'helper-requests/',
      'rescue-snapshots/',
      '.audit/',
    ]) {
      expect(gitignore.split(/\r?\n/).map((l) => l.trim())).toContain(required);
    }

    for (const candidate of [
      'backups.json',
      'sub/dir/backups.json',
      'integrity.key',
      'operation.lock',
      'portable.mode',
      'Cryptography.reg',
      '.data/backups.json',
      'helper-requests/req.json',
      'rescue-snapshots/snap.json',
      '.audit/shot.png',
    ]) {
      expect(
        () => execFileSync('git', ['check-ignore', '--no-index', '-q', candidate], { cwd: projectRoot }),
        candidate
      ).not.toThrow();
    }

    // 合成 fixture 不得被误忽略
    expect(
      () => execFileSync('git', ['check-ignore', '--no-index', '-q', 'tests/fixtures/list-backups.json'], { cwd: projectRoot })
    ).toThrow();
  });

  it('已跟踪文本文件不含常见 GitHub Token、私钥头或云访问密钥', () => {
    const tracked = execFileSync('git', ['ls-files'], { cwd: projectRoot, encoding: 'utf8' })
      .split(/\r?\n/)
      .filter(Boolean)
      .filter((p) => !/\.(png|ico|icns|jpg|webp|gif)$/i.test(p));
    const patterns = [
      new RegExp('(?<![A-Za-z0-9])ghp' + '_[A-Za-z0-9]{20,}'),
      new RegExp('github' + '_pat_[A-Za-z0-9_]{22,}'),
      new RegExp('-----BEGIN [A-Z ]*PRIVATE' + ' KEY-----'),
      new RegExp('AKIA' + '[0-9A-Z]{16}'),
    ];
    const offenders: string[] = [];
    for (const p of tracked) {
      const content = readFileSync(join(projectRoot, p), 'utf8');
      if (patterns.some((re) => re.test(content))) offenders.push(p);
    }
    expect(offenders).toEqual([]);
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
