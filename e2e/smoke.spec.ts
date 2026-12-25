import { test, expect, type Page } from '@playwright/test';
import {
  installIpcMock,
  loadListBackupsFixture,
  defaultBackups,
  A,
  B,
  C,
  PREVIEW,
} from './helpers/mockIpc';

async function gotoApp(page: Page) {
  await page.goto('/');
  await expect(page.getByRole('heading', { name: '当前 MachineGuid' })).toBeVisible();
  await expect(page.getByRole('button', { name: '备份机器码' })).toBeEnabled();
}

test.beforeEach(async ({ page }) => {
  await page.setViewportSize({ width: 900, height: 700 });
});

test('initializes camelCase payloads, grouped rollback cards and no horizontal overflow', async ({ page }) => {
  await installIpcMock(page);
  await gotoApp(page);

  await expect(page.getByText(A, { exact: true }).first()).toBeVisible();
  await expect(page.getByText('v3.1.0')).toBeVisible();
  await expect(page.getByRole('button', { name: '随机生成' })).toBeEnabled();
  await expect(page.getByRole('button', { name: '自定义替换' })).toBeEnabled();

  const cards = page.getByTestId('backup-card');
  // 4 张回滚点组卡（op1 组 + 手动 m_1 + op2 组 + leg_1）+ cur_manual = 5 个分组
  await expect(cards).toHaveCount(5);
  await expect(page.getByText('例行换机操作说明').first()).toBeVisible();
  await expect(page.getByText('64 位视图 · REG_SZ').first()).toBeVisible();

  const restoreButtons = page.getByRole('button', { name: '恢复', exact: true });
  expect(await restoreButtons.count()).toBeGreaterThanOrEqual(3);

  const overflow = await page.evaluate(() => document.documentElement.scrollWidth > window.innerWidth);
  expect(overflow).toBe(false);
});

test('manual backup uses toast (not modal), inserts at top and leaves note blank by default', async ({ page }) => {
  await installIpcMock(page, { backups: loadListBackupsFixture() });
  await gotoApp(page);

  const beforeCount = await page.getByTestId('backup-card').count();
  await page.getByRole('button', { name: '备份机器码' }).click();

  await expect(page.getByTestId('toast-item').first()).toBeVisible();
  await expect(page.getByTestId('toast-item').first()).toContainText('备份成功');
  await expect(page.getByRole('dialog')).toHaveCount(0);
  await expect(page.getByTestId('backup-card').first()).toContainText('手动快照');
  await expect(page.getByTestId('backup-card')).toHaveCount(beforeCount + 1);

  const desc = await page.evaluate(() => (window as any).__mock.lastBackupDescription);
  expect(desc).toBeNull();
});

test('custom replace validates prechecks, traps focus, Esc closes, single-step write and toast', async ({ page }) => {
  await installIpcMock(page);
  await gotoApp(page);

  await page.getByRole('button', { name: '自定义替换' }).click();
  await expect(page.getByRole('heading', { name: '自定义替换 MachineGuid' })).toBeVisible();
  await expect(page.getByRole('dialog')).toHaveCount(1);

  const input = page.getByPlaceholder('粘贴或输入新的 36 位 GUID');
  await expect(input).toBeFocused();

  // Focus trap: Tab never escapes dialog
  for (let i = 0; i < 10; i++) {
    await page.keyboard.press('Tab');
    const inside = await page.evaluate(() => {
      const d = document.querySelector('[role="dialog"]');
      return !!d && d.contains(document.activeElement);
    });
    expect(inside).toBe(true);
  }

  await input.fill('00000000-0000-0000-0000-000000000000');
  await expect(page.getByText(/全 0/)).toBeVisible();
  const confirmBtn = page.getByRole('button', { name: '确认替换', exact: true });
  await expect(confirmBtn).toBeDisabled();

  await input.fill('FFFFFFFF-FFFF-FFFF-FFFF-FFFFFFFFFFFF');
  await expect(page.getByText(/全 F/)).toBeVisible();
  await expect(confirmBtn).toBeDisabled();

  await input.fill(A.toLowerCase());
  await expect(page.getByText('与当前机器码相同，无需替换')).toBeVisible();
  await expect(confirmBtn).toBeDisabled();

  await page.keyboard.press('Escape');
  await expect(page.getByRole('dialog')).toHaveCount(0);

  // Reopen and write directly (one UAC max, no second modal)
  await page.getByRole('button', { name: '自定义替换' }).click();
  await page.getByPlaceholder('粘贴或输入新的 36 位 GUID').fill(B.toLowerCase());
  await page.locator('#replace-desc-input').fill('Playwright 替换');
  await expect(confirmBtn).toBeEnabled();
  await confirmBtn.click();

  await expect(page.getByRole('dialog')).toHaveCount(0);
  await expect(page.getByTestId('toast-item').first()).toContainText('替换');
  await expect(page.getByTestId('current-machine-id-card')).toContainText(B);
});

test('UAC cancel during custom replace keeps current GUID intact and shows neutral info toast', async ({ page }) => {
  await installIpcMock(page);
  await gotoApp(page);

  await page.evaluate(() => { (window as any).__mock.writeBehavior = 'cancel'; });
  await page.getByRole('button', { name: '自定义替换' }).click();
  await page.getByPlaceholder('粘贴或输入新的 36 位 GUID').fill(B);
  await page.getByRole('button', { name: '确认替换', exact: true }).click();

  await expect(page.getByTestId('toast-item').first()).toContainText('UAC');
  await expect(page.getByRole('heading', { name: '自定义替换 MachineGuid' })).toBeVisible();
  await expect(page.getByRole('dialog')).toHaveCount(1);
  const cardText = (await page.getByTestId('current-machine-id-card').textContent()) || '';
  expect(cardText).toContain(A);
  expect(cardText).not.toContain('已取消');
});

test('random generation opens preview modal directly, auto-refreshes expired preview and confirms once', async ({ page }) => {
  await installIpcMock(page);
  await gotoApp(page);

  await page.getByRole('button', { name: '随机生成' }).click();
  await expect(page.getByRole('heading', { name: '随机生成 MachineGuid' })).toBeVisible();
  await expect(page.getByRole('heading', { name: '确认随机生成' })).toHaveCount(0);
  await expect(page.getByRole('dialog')).toHaveCount(1);
  await expect(page.getByText(PREVIEW, { exact: true })).toBeVisible();
  await expect(page.getByText(/剩余 \d{2}:\d{2}/)).toBeVisible();

  // Set expired-once mode and confirm
  await page.evaluate(() => { (window as any).__mock.previewBehavior = 'expiredOnce'; });
  await page.getByRole('button', { name: '确认替换', exact: true }).click();
  await expect(page.getByTestId('toast-item').first()).toContainText('预览');
  await expect.poll(() => page.evaluate(() => (window as any).__mock.counts.preview)).toBe(2);
  await expect(page.getByRole('dialog')).toHaveCount(1);

  await page.locator('#generate-desc-input').fill('随机换码');
  await page.getByRole('button', { name: '确认替换', exact: true }).click();
  await expect(page.getByRole('dialog')).toHaveCount(0);
  await expect(page.getByTestId('toast-item').filter({ hasText: '生成' }).first()).toBeVisible();
  await expect(page.getByTestId('current-machine-id-card')).toContainText(PREVIEW);
});

test('random preview initial failure disables confirm and manual refresh recovers', async ({ page }) => {
  await installIpcMock(page, { previewFailInitial: true });
  await gotoApp(page);

  await page.getByRole('button', { name: '随机生成' }).click();
  await expect(page.getByText('CSPRNG 预览暂不可用')).toBeVisible();
  const confirmBtn = page.getByRole('button', { name: '确认替换', exact: true });
  await expect(confirmBtn).toBeDisabled();

  await page.getByRole('button', { name: '重新生成预览' }).click();
  await expect(page.getByText(PREVIEW, { exact: true })).toBeVisible();
  await expect(confirmBtn).toBeEnabled();
});

test('view filters and keyword search switch between rollback, manual and all records', async ({ page }) => {
  const fixture = defaultBackups();
  await installIpcMock(page, { backups: fixture });
  await gotoApp(page);

  // Expand folded post detail inside group card
  await page.getByRole('button', { name: /展开写后记录详情/ }).first().click();
  await expect(page.getByTestId('backup-card').first()).toContainText(C);

  await page.getByRole('button', { name: '手动备份' }).click();
  await expect(page.getByText('手动留存点')).toBeVisible();
  await expect(page.getByText('例行换机操作说明')).toHaveCount(0);

  await page.getByRole('button', { name: '全部记录' }).click();
  await expect(page.getByTestId('backup-card')).toHaveCount(fixture.length);

  await page.getByRole('searchbox', { name: '搜索备份' }).fill('手动留存点');
  await expect(page.getByTestId('backup-card')).toHaveCount(1);
});

test('restore via visible 恢复 button: one blue-variant confirm, pre-line multiline, success toast', async ({ page }) => {
  await installIpcMock(page);
  await gotoApp(page);

  // cancel first confirm via Escape to ensure no restore executed
  const restoreBtn = page.getByRole('button', { name: '恢复', exact: true }).first();
  await restoreBtn.click();
  await expect(page.getByRole('heading', { name: '确认恢复原始快照' })).toBeVisible();
  await expect(page.getByRole('dialog')).toHaveCount(1);

  const descP = page.getByRole('dialog').locator('p').first();
  await expect(descP).toHaveCSS('white-space', 'pre-line');
  const inner = await descP.innerText();
  expect(inner.includes('\n')).toBe(true);
  await expect(descP).toContainText('当前值');
  await expect(descP).toContainText(A);

  const okBtn = page.getByRole('button', { name: '确认恢复' });
  await expect(okBtn).toHaveClass(/bg-blue-600/);
  await okBtn.click();

  await expect(page.getByRole('dialog')).toHaveCount(0);
  await expect(page.getByTestId('toast-item').filter({ hasText: '恢复' }).first()).toBeVisible();
  await expect(page.getByTestId('current-machine-id-card')).toContainText(A);
});

test('backup list load failure renders error card with retry and never shows 暂无备份', async ({ page }) => {
  await installIpcMock(page, { listShouldFail: true });
  await gotoApp(page);

  await expect(page.getByText('备份库加载失败')).toBeVisible();
  await expect(page.getByText('暂无备份')).toHaveCount(0);

  await page.evaluate(() => { (window as any).__mock.listShouldFail = false; });
  await page.getByRole('button', { name: '重试加载' }).click();
  await expect(page.getByText('备份库加载失败')).toHaveCount(0);
  await expect(page.getByTestId('backup-card').first()).toBeVisible();
});

test('inconsistent startup shows persistent recovery card that survives reload and recovers to pre-snapshot', async ({ browser }) => {
  const context = await browser.newContext({ viewport: { width: 1100, height: 780 } });
  const page = await context.newPage();
  const report = {
    operationId: 'op_inc',
    kind: 'replace' as const,
    status: 'inconsistent' as const,
    wasInterrupted: false,
    originalGuid: A,
    targetGuid: B,
    currentGuid: '77777777-6666-4555-8444-333333333333',
    currentRawDataHex: 'ABCD1234',
    backupId: 'op1_pre',
    message: '当前值既不是原值也不是目标值',
    reportedAt: 1_700_002_000,
  };
  await installIpcMock(page, { recoveryReport: report });
  await page.goto('/');
  await expect(page.getByRole('heading', { name: '当前 MachineGuid' })).toBeVisible();

  await expect(page.getByText('op1_pre', { exact: true })).toBeVisible();
  await expect(page.getByRole('dialog')).toHaveCount(0);

  // Reload must not resurrect or lose state: report was never acknowledged
  await page.reload();
  await expect(page.getByText('op1_pre', { exact: true })).toBeVisible();
  const ackCount = await page.evaluate(() => (window as any).__mock.counts.ack);
  expect(ackCount).toBe(0);

  await expect(page.getByRole('button', { name: '随机生成', exact: true })).toBeDisabled();
  await expect(page.getByRole('button', { name: '自定义替换', exact: true })).toBeDisabled();
  await expect(page.getByRole('button', { name: '备份机器码', exact: true })).toBeEnabled();
  await expect(page.locator('footer')).toContainText('写入已锁定');

  await page.getByRole('button', { name: '复制诊断信息' }).click();
  await expect(page.getByTestId('toast-item').first()).toContainText('诊断信息');
  const copied = await page.evaluate(() => (window as any).__mock.lastCopied);
  expect(copied).toContain('op1_pre');

  await page.getByRole('button', { name: '恢复到写前快照' }).click();
  await expect(page.getByRole('dialog')).toHaveCount(1);
  await page.getByRole('button', { name: '确认恢复', exact: true }).click();

  await expect(page.getByText('op1_pre', { exact: true })).toHaveCount(0);
  await expect(page.getByTestId('toast-item').filter({ hasText: '恢复' }).first()).toBeVisible();
  const recoverArgs = await page.evaluate(() => (window as any).__mock.counts.recover);
  expect(recoverArgs).toBe(1);
  await context.close();
});

test('help and about footer links open real accessible dialogs and export reports skippedInvalidCount', async ({ page }) => {
  await installIpcMock(page);
  await gotoApp(page);

  await page.getByRole('button', { name: '帮助文档' }).click();
  await expect(page.getByRole('heading', { name: '使用帮助' })).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(page.getByRole('dialog')).toHaveCount(0);

  await page.getByRole('button', { name: '关于', exact: true }).click();
  await expect(page.getByRole('heading', { name: '关于 MachineID-Manage' })).toBeVisible();
  await page.getByRole('dialog').getByRole('button', { name: '关闭', exact: true }).last().click();
  await expect(page.getByRole('dialog')).toHaveCount(0);

  await page.getByRole('button', { name: '导出', exact: true }).click();
  await expect(page.getByTestId('toast-item').first()).toContainText('跳过 1 条损坏记录');
});
