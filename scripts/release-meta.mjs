#!/usr/bin/env node
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');

function read(relativePath) {
  return fs.readFileSync(path.join(root, relativePath), 'utf8');
}

function parseWorkspaceVersion(cargoToml) {
  const heading = '[workspace.package]';
  const start = cargoToml.indexOf(heading);
  if (start === -1) {
    throw new Error('Cargo.toml 缺少 [workspace.package]');
  }
  const rest = cargoToml.slice(start + heading.length);
  const nextSection = rest.search(/^\[/m);
  const section = nextSection === -1 ? rest : rest.slice(0, nextSection);
  const match = section.match(/^version\s*=\s*"([^"]+)"/m);
  if (!match) {
    throw new Error('Cargo.toml 的 [workspace.package] 缺少 version');
  }
  return match[1];
}

function parseCargoLockVersion(cargoLock) {
  const blocks = cargoLock.split('[[package]]').slice(1);
  const block = blocks.find((item) => /^name = "machineid-manage"\s*$/m.test(item));
  if (!block) {
    throw new Error('Cargo.lock 找不到 machineid-manage 包');
  }
  const match = block.match(/^version = "([^"]+)"/m);
  if (!match) {
    throw new Error('Cargo.lock 的 machineid-manage 包缺少 version');
  }
  return match[1];
}

function collect() {
  const packageJson = JSON.parse(read('package.json'));
  const packageLock = JSON.parse(read('package-lock.json'));
  const tauriConfig = JSON.parse(read('src-tauri/tauri.conf.json'));
  const values = [
    ['package.json', packageJson.version],
    ['package-lock.json', packageLock.version],
    ['package-lock.json packages[""]', packageLock.packages && packageLock.packages[''] ? packageLock.packages[''].version : undefined],
    ['Cargo.toml [workspace.package]', parseWorkspaceVersion(read('Cargo.toml'))],
    ['Cargo.lock machineid-manage', parseCargoLockVersion(read('Cargo.lock'))],
    ['src-tauri/tauri.conf.json', tauriConfig.version]
  ];
  return { version: String(packageJson.version || ''), values };
}

function verify(info) {
  const problems = [];
  if (!/^\d+\.\d+\.\d+(?:[-+][0-9A-Za-z.-]+)?$/.test(info.version)) {
    problems.push('package.json version 不是合法的语义化版本: ' + JSON.stringify(info.version));
  }
  for (const [label, value] of info.values) {
    if (value !== info.version) {
      problems.push(label + ' = ' + JSON.stringify(value) + '，应为 ' + JSON.stringify(info.version));
    }
  }
  if (problems.length > 0) {
    throw new Error('版本元数据不一致:\n  - ' + problems.join('\n  - '));
  }
}

function escapeRegExp(value) {
  return value.replace(/[.*+?^$()|[\]{}\\]/g, '\\$&');
}

function extractSection(text, version, label) {
  const lines = text.split(/\r?\n/);
  const heading = new RegExp('^## \\[(?:v)?' + escapeRegExp(version) + '\\]\\s*-\\s*\\d{4}-\\d{2}-\\d{2}\\s*$');
  const start = lines.findIndex((line) => heading.test(line));
  if (start === -1) {
    throw new Error(label + ' 缺少 ## [' + version + '] 章节（带日期）');
  }
  let end = lines.length;
  for (let index = start + 1; index < lines.length; index += 1) {
    const line = lines[index];
    if (/^## \[/.test(line) || /^---\s*$/.test(line) || /^\[[^\]]+\]:\s+\S+/.test(line)) {
      end = index;
      break;
    }
  }
  const body = lines.slice(start + 1, end).join('\n').trim();
  if (!body) {
    throw new Error(label + ' 的 ' + version + ' 章节为空');
  }
  return body;
}

function buildNotes(version) {
  if (!/^\d+\.\d+\.\d+(?:[-+][0-9A-Za-z.-]+)?$/.test(version)) {
    throw new Error('版本号不合法: ' + version);
  }
  const zh = extractSection(read('CHANGELOG.zh.md'), version, 'CHANGELOG.zh.md');
  const en = extractSection(read('CHANGELOG.md'), version, 'CHANGELOG.md');
  return [
    '## 中文',
    '',
    zh,
    '',
    '## English',
    '',
    en,
    '',
    '---',
    '',
    'Windows x64 安装包、便携版与 SHA256SUMS.txt 见本页下方 Assets。',
    '',
    'Windows x64 installers, the portable ZIP and SHA256SUMS.txt are attached under Assets below.',
    ''
  ].join('\n');
}

function main() {
  const [command, ...rest] = process.argv.slice(2);
  if (command === 'version') {
    const info = collect();
    verify(info);
    process.stdout.write(info.version + '\n');
    return;
  }
  if (command === 'check') {
    const info = collect();
    verify(info);
    process.stdout.write('版本一致: ' + info.version + '（' + info.values.length + ' 处版本来源）\n');
    return;
  }
  if (command === 'notes') {
    if (!rest[0]) {
      throw new Error('用法: node scripts/release-meta.mjs notes <version>');
    }
    process.stdout.write(buildNotes(rest[0]));
    return;
  }
  process.stderr.write('用法: node scripts/release-meta.mjs <version|check|notes <version>>\n');
  process.exit(64);
}

try {
  main();
} catch (error) {
  process.stderr.write('release-meta: ' + (error instanceof Error ? error.message : String(error)) + '\n');
  process.exit(1);
}
