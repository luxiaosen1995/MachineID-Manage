import { test, expect } from '@playwright/test';
import { installIpcMock, B } from './helpers/mockIpc';

test('900x700 shows at least two complete backup cards and restore buttons above fold without overflow', async ({ page }) => {
  await page.setViewportSize({ width: 900, height: 700 });
  await installIpcMock(page);
  await page.goto('/');
  await expect(page.getByRole('button', { name: '恢复', exact: true }).first()).toBeVisible();

  const restores = page.getByRole('button', { name: '恢复', exact: true });
  const count = await restores.count();
  const boxes: Array<{ x: number; y: number; width: number; height: number; bottom: number }> = [];
  for (let i = 0; i < Math.min(count, 3); i++) {
    const b = await restores.nth(i).boundingBox();
    expect(b).not.toBeNull();
    if (b) boxes.push({ ...b, bottom: b.y + b.height });
  }

  // First restore button bottom well inside 700, second restore button also fully inside 700
  expect(boxes[0].bottom).toBeLessThan(700);
  expect(boxes[1].bottom).toBeLessThan(700);

  // At least 2 restore buttons enabled and clickable
  await expect(restores.nth(0)).toBeEnabled();
  await expect(restores.nth(1)).toBeEnabled();

  // No independent StatusBar card
  await expect(page.getByText('系统状态')).toHaveCount(0);

  const overflow = await page.evaluate(() => document.documentElement.scrollWidth > window.innerWidth);
  expect(overflow).toBe(false);

  // Page-level single scroll below xl: list body itself does not create an inner scrollbar at 900px
  const innerOverflowY = await page.getByTestId('backup-list-scroll').evaluate((el) => getComputedStyle(el).overflowY);
  expect(innerOverflowY).not.toBe('scroll');

  process.stdout.write('VIEWPORT_900x700_RESTORE_BOXES=' + JSON.stringify(boxes) + '\n');
});

test('700x500 keeps three main action buttons and dialog header/footer inside viewport', async ({ page }) => {
  await page.setViewportSize({ width: 700, height: 500 });
  await installIpcMock(page);
  await page.goto('/');
  await expect(page.getByRole('button', { name: '备份机器码' })).toBeVisible();

  for (const name of ['备份机器码', '随机生成', '自定义替换']) {
    const btn = page.getByRole('button', { name, exact: true });
    const b = await btn.boundingBox();
    expect(b).not.toBeNull();
    if (b) {
      expect(b.y).toBeGreaterThanOrEqual(0);
      expect(b.y + b.height).toBeLessThanOrEqual(500);
    }
  }

  // At minimum window size the first visible rollback card's 恢复 button should also be above fold
  const firstRestore = page.getByRole('button', { name: '恢复', exact: true }).first();
  const rb = await firstRestore.boundingBox();
  expect(rb).not.toBeNull();
  if (rb) expect(rb.y + rb.height).toBeLessThanOrEqual(500);

  // Open replace modal and fill valid value so comparison/preview blocks expand
  await page.getByRole('button', { name: '自定义替换', exact: true }).click();
  await expect(page.getByRole('heading', { name: '自定义替换 MachineGuid' })).toBeVisible();
  await page.getByPlaceholder('粘贴或输入新的 36 位 GUID').fill(B);

  const titleBox = await page.getByRole('heading', { name: '自定义替换 MachineGuid' }).boundingBox();
  const confirmBox = await page.getByRole('button', { name: '确认替换', exact: true }).boundingBox();
  const dialogBox = await page.getByRole('dialog').boundingBox();
  expect(titleBox!.y).toBeGreaterThanOrEqual(0);
  expect(dialogBox!.y).toBeGreaterThanOrEqual(0);
  expect(dialogBox!.y + dialogBox!.height).toBeLessThanOrEqual(500);
  expect(confirmBox!.y + confirmBox!.height).toBeLessThanOrEqual(500);

  // Esc closes when not busy
  await page.keyboard.press('Escape');
  await expect(page.getByRole('dialog')).toHaveCount(0);

  const overflow = await page.evaluate(() => document.documentElement.scrollWidth > window.innerWidth);
  expect(overflow).toBe(false);
  process.stdout.write('VIEWPORT_700x500_DIALOG_BOX=' + JSON.stringify(dialogBox) + ' CONFIRM_BOX=' + JSON.stringify(confirmBox) + '\n');
});

test('1914x1057 uses wide dual-column workbench (>1300px main), list-only scroll and no page overflow', async ({ page }) => {
  await page.setViewportSize({ width: 1914, height: 1057 });
  await installIpcMock(page);
  await page.goto('/');
  await expect(page.getByTestId('backup-card').first()).toBeVisible();

  const mainBox = await page.locator('main').boundingBox();
  expect(mainBox).not.toBeNull();
  expect(mainBox!.width).toBeGreaterThan(1300);

  // Two columns side by side at xl: BackupList right of CurrentMachineId
  const curBox = await page.locator('section').filter({ has: page.getByRole('heading', { name: '当前 MachineGuid' }) }).boundingBox();
  const listSectionBox = await page.locator('section').filter({ has: page.getByRole('heading', { name: '备份与恢复' }) }).boundingBox();
  expect(listSectionBox!.x).toBeGreaterThan(curBox!.x + curBox!.width - 2);
  expect(listSectionBox!.height).toBeGreaterThan(500);

  const listOverflowY = await page.getByTestId('backup-list-scroll').evaluate((el) => getComputedStyle(el).overflowY);
  expect(listOverflowY).toBe('auto');

  // Outer document has no vertical overflow (xl:h-dvh + xl:overflow-hidden)
  const docMetrics = await page.evaluate(() => ({
    scrollH: document.documentElement.scrollHeight,
    innerH: window.innerHeight,
    scrollW: document.documentElement.scrollWidth,
    innerW: window.innerWidth,
    mainH: document.querySelector('main')?.getBoundingClientRect().height,
    listPanelH: document.querySelector('section.glass-card.flex.flex-col')?.getBoundingClientRect().height,
  }));
  expect(docMetrics.scrollH).toBeLessThanOrEqual(docMetrics.innerH + 1);
  expect(docMetrics.scrollW).toBeLessThanOrEqual(docMetrics.innerW);
  process.stdout.write('VIEWPORT_1914_METRICS=' + JSON.stringify({ mainBox, curBox, listSectionBox, docMetrics }) + '\n');
});

test('1366x768 laptop also renders without horizontal overflow', async ({ page }) => {
  await page.setViewportSize({ width: 1366, height: 768 });
  await installIpcMock(page);
  await page.goto('/');
  await expect(page.getByRole('button', { name: '恢复', exact: true }).first()).toBeVisible();
  const overflow = await page.evaluate(() => document.documentElement.scrollWidth > window.innerWidth);
  expect(overflow).toBe(false);
});
