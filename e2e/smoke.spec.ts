import { test, expect, type Page } from '@playwright/test';

const A = '550E8400-E29B-41D4-A716-446655440000';
const B = '12345678-1234-4234-8234-123456789012';
const PREVIEW = '9E1A4C6B-12F3-4A7B-8C9D-0E1F2A3B4C5D';

async function installIpcMock(page: Page) {
  await page.addInitScript(
    ({ a, preview }) => {
      let backups: Array<Record<string, unknown>> = [];
      const invoke = async (command: string, args?: Record<string, unknown>) => {
        switch (command) {
          case 'check_permission_command':
            return {
              success: true,
              hasPermission: false,
              method: 'registry_write',
              errorType: null,
              errorMessage: null,
              debugInfo: null,
            };
          case 'read_machine_id':
            return { success: true, guid: a, source: 'HKLM\\SOFTWARE\\Microsoft\\Cryptography' };
          case 'get_app_version':
            return '2.2.0';
          case 'get_recovery_status_command':
            return null;
          case 'list_backups':
            return { success: true, backups, count: backups.length };
          case 'backup_machine_guid': {
            const backup = {
              id: 'manual_smoke_pre',
              operationId: 'manual_smoke',
              guid: a,
              source: 'HKLM\\SOFTWARE\\Microsoft\\Cryptography',
              timestamp: 1_700_000_000,
              reason: 'manual',
              registryPath: 'SOFTWARE\\Microsoft\\Cryptography',
              registryView: 'registry64',
              valueType: 1,
              rawDataHex: '00',
              sha256: 'smoke',
              appVersion: '2.2.0',
              description: args?.description || undefined,
              valid: true,
              restorable: true,
              equalsCurrent: true,
            };
            backups = [backup, ...backups];
            return { success: true, backup };
          }
          case 'preview_random_guid_command':
            return {
              success: true,
              previewId: 'preview_smoke',
              guid: preview,
              expiresAt: 9_999_999_999_999,
            };
          default:
            throw new Error(`IPC not mocked in smoke test: ${command}`);
        }
      };
      (window as unknown as { __TAURI_INTERNALS__: unknown }).__TAURI_INTERNALS__ = {
        invoke,
        transformCallback: () => 0,
        unregisterCallback: () => undefined,
        convertFileSrc: (path: string) => path,
      };
    },
    { a: A, preview: PREVIEW }
  );
}

test.beforeEach(async ({ page }) => {
  await installIpcMock(page);
  await page.goto('/');
  await expect(page.getByRole('heading', { name: '当前 MachineGuid' })).toBeVisible();
});

test('initializes with the Rust-shaped camelCase payload and shows current GUID', async ({ page }) => {
  await expect(page.getByText(A, { exact: true }).first()).toBeVisible();
  await expect(page.getByText('准备就绪')).toBeVisible();
  await expect(page.getByRole('button', { name: '备份机器码' })).toBeEnabled();
});

test('manual backup persists a verified item and surfaces the real AlertDialog', async ({ page }) => {
  await page.getByRole('button', { name: '备份机器码' }).click();
  await expect(page.getByRole('heading', { name: '备份成功' })).toBeVisible();
  await expect(page.getByText('校验通过')).toBeVisible();
  await expect(page.getByText(/已保存经过校验的原始快照/)).toBeVisible();
  await page.getByRole('button', { name: '确定' }).click();
  await expect(page.getByText('手动快照')).toBeVisible();
});

test('unprivileged UI still validates and uses backend preview; helper only runs on backend write', async ({ page }) => {
  await page.getByRole('button', { name: '自定义替换' }).click();
  await expect(page.getByRole('heading', { name: '自定义替换 MachineGuid' })).toBeVisible();
  const input = page.locator('input[maxlength="36"]');
  await input.fill('invalid-guid');
  await input.blur();
  await expect(page.getByRole('button', { name: '确认替换' })).toBeDisabled();

  await input.fill(B);
  await expect(page.getByRole('button', { name: '确认替换' })).toBeEnabled();
  await page.getByRole('button', { name: '关闭' }).click();

  await page.getByRole('button', { name: '随机生成' }).click();
  await expect(page.getByRole('heading', { name: '确认随机生成' })).toBeVisible();
  await page.getByRole('button', { name: '生成', exact: true }).click();
  await expect(page.getByRole('heading', { name: '随机生成 MachineGuid' })).toBeVisible();
  await expect(page.getByText(PREVIEW)).toBeVisible();
  await expect(page.getByRole('button', { name: '确认替换' })).toBeEnabled();
});
