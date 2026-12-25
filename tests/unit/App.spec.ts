import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { flushPromises, mount, type VueWrapper } from '@vue/test-utils';
import { createPinia, setActivePinia } from 'pinia';
import App from '@/App.vue';
import { useDialogStore } from '@stores/dialog';
import { useMachineIdStore } from '@stores/machineId';
import { useToastStore } from '@stores/toast';
import { clickEl, dialogEl, findButton, settle } from './helpers/dom';

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }));
vi.mock('@tauri-apps/plugin-clipboard-manager', () => ({ writeText: vi.fn() }));
vi.mock('@tauri-apps/plugin-dialog', () => ({ open: vi.fn(), save: vi.fn() }));
import { invoke } from '@tauri-apps/api/core';
import { writeText } from '@tauri-apps/plugin-clipboard-manager';
const mockedInvoke = vi.mocked(invoke);
const A = '550E8400-E29B-41D4-A716-446655440000';
const B = '12345678-1234-4234-8234-123456789012';
const C = '33333333-4444-4555-8666-777777777777';

let wrapper: VueWrapper | undefined;

function mockBaseCommands(report: unknown) {
  mockedInvoke.mockImplementation(async (command) => {
    switch (command) {
      case 'check_permission_command':
        return { success: true, hasPermission: false, method: 'registry_write' };
      case 'read_machine_id':
        return { success: true, guid: C, source: 'HKLM\\SOFTWARE\\Microsoft\\Cryptography' };
      case 'get_app_version':
        return '3.1.0';
      case 'get_recovery_status_command':
        return report;
      case 'list_backups':
        return { success: true, backups: [], count: 0 };
      case 'recover_from_inconsistent_command':
        return { success: true, status: 'committed', previousGuid: C, newGuid: A, currentGuid: A, warnings: [], message: '已恢复到写前快照' };
      case 'acknowledge_recovery_command':
        return { success: true };
      default:
        throw new Error('unexpected command: ' + String(command));
    }
  });
}

async function mountApp() {
  wrapper = mount(App, { attachTo: document.body });
  await flushPromises();
  await settle(40);
  return wrapper;
}

describe('App layout and recovery closed loop', () => {
  beforeEach(() => {
    setActivePinia(createPinia());
    vi.clearAllMocks();
    document.body.innerHTML = '';
  });
  afterEach(() => {
    wrapper?.unmount();
    wrapper = undefined;
    document.body.innerHTML = '';
    vi.restoreAllMocks();
  });

  it('unresolved inconsistent renders persistent recovery card (no auto-ack modal), copy diagnostics and recover-to-snapshot flow works', async () => {
    const report = {
      operationId: 'op_recovery',
      kind: 'replace',
      status: 'inconsistent',
      wasInterrupted: false,
      originalGuid: A,
      targetGuid: B,
      currentGuid: C,
      currentRawDataHex: 'DEADBEEF',
      backupId: 'op_recovery_pre',
      message: '当前值既不是原值也不是目标值',
      reportedAt: 1,
    };
    mockBaseCommands(report);
    vi.mocked(writeText).mockResolvedValue(undefined);

    await mountApp();
    const dialog = useDialogStore();
    expect(dialog.alertVisible).toBe(false);
    expect(useMachineIdStore().recoveryReport?.backupId).toBe('op_recovery_pre');

    const text = document.body.textContent || '';
    expect(text).toContain('op_recovery_pre');
    expect(text).toContain(A);
    expect(text).toContain(B);
    expect(text).toContain(C);

    expect(mockedInvoke.mock.calls.some((c) => c[0] === 'acknowledge_recovery_command')).toBe(false);

    const copyDiag = findButton('复制诊断信息')!;
    await clickEl(copyDiag);
    await flushPromises();
    expect(writeText).toHaveBeenCalledWith(expect.stringContaining('op_recovery_pre'));
    expect(writeText).toHaveBeenCalledWith(expect.stringContaining(A));

    const recoverBtn = findButton('恢复到写前快照')!;
    expect(recoverBtn).toBeTruthy();
    await clickEl(recoverBtn);
    await settle(40);
    const confirmBtn = Array.from(dialogEl().querySelectorAll('button')).find((b) => b.textContent?.includes('确认恢复'))!;
    await clickEl(confirmBtn);
    await flushPromises();
    await settle(40);

    expect(mockedInvoke).toHaveBeenCalledWith('recover_from_inconsistent_command', {
      backupId: 'op_recovery_pre',
      expectedCurrentHex: 'DEADBEEF',
    });
    expect(useMachineIdStore().recoveryReport).toBeNull();
    expect(document.body.textContent).not.toContain('复制诊断信息');
    expect(useToastStore().toasts.some((t) => t.type === 'success')).toBe(true);
  });

  it('committed/rolledBack startup report shows explanation dialog and acknowledges only after user confirms close', async () => {
    const report = {
      operationId: 'op_rb',
      kind: 'restore',
      status: 'rolledBack',
      wasInterrupted: true,
      originalGuid: A,
      targetGuid: B,
      currentGuid: A,
      backupId: 'op_rb_pre',
      message: '写前源值变化已回滚',
      reportedAt: 1,
    };
    mockBaseCommands(report);
    await mountApp();

    const dialog = useDialogStore();
    expect(dialog.alertVisible).toBe(true);
    expect(dialog.alertConfig.message).toContain(A);
    expect(mockedInvoke.mock.calls.some((c) => c[0] === 'acknowledge_recovery_command')).toBe(false);

    const okBtn = Array.from(dialogEl().querySelectorAll('button')).find((b) => b.textContent?.trim() === '确定')!;
    await clickEl(okBtn);
    await flushPromises();
    expect(mockedInvoke).toHaveBeenCalledWith('acknowledge_recovery_command');
    expect(useMachineIdStore().recoveryReport).toBeNull();
    expect(dialog.alertVisible).toBe(false);
  });

  it('acknowledge failure on terminal report keeps report state and informs user instead of wiping it', async () => {
    const report = {
      operationId: 'op_rb2',
      kind: 'replace',
      status: 'committed',
      wasInterrupted: false,
      originalGuid: A,
      targetGuid: B,
      backupId: 'op_rb2_pre',
      message: '已提交',
      reportedAt: 1,
    };
    mockBaseCommands(report);
    mockedInvoke.mockImplementation(async (command) => {
      if (command === 'acknowledge_recovery_command') throw { code: 'storageFailed', message: '无法删除报告文件' };
      switch (command) {
        case 'check_permission_command': return { success: true, hasPermission: false, method: 'registry_write' };
        case 'read_machine_id': return { success: true, guid: B, source: 'HKLM' };
        case 'get_app_version': return '3.1.0';
        case 'get_recovery_status_command': return report;
        case 'list_backups': return { success: true, backups: [], count: 0 };
        default: throw new Error('unexpected ' + String(command));
      }
    });

    await mountApp();
    expect(useDialogStore().alertVisible).toBe(true);
    const okBtn = Array.from(dialogEl().querySelectorAll('button')).find((b) => b.textContent?.trim() === '确定')!;
    await clickEl(okBtn);
    await flushPromises();
    await settle(30);
    expect(useMachineIdStore().recoveryReport).not.toBeNull();
  });

  it('uses responsive workbench container, no max-w-5xl, no independent StatusBar card, mounts ToastHost, manages contextmenu listener', async () => {
    mockBaseCommands(null);
    await mountApp();
    const rootEl = wrapper!.find('div').element as HTMLElement;
    expect(rootEl.className).toContain('xl:h-dvh');
    expect(rootEl.className).toContain('xl:overflow-hidden');
    expect(document.querySelector('main')?.className).toContain('max-w-[1600px]');
    expect(document.body.innerHTML).not.toContain('max-w-5xl');
    expect(document.body.textContent).not.toContain('修改注册表前请备份您的数据');

    const plain = new MouseEvent('contextmenu', { bubbles: true, cancelable: true });
    wrapper!.element.dispatchEvent(plain);
    expect(plain.defaultPrevented).toBe(true);

    const input = document.createElement('input');
    document.body.appendChild(input);
    const ev = new MouseEvent('contextmenu', { bubbles: true, cancelable: true });
    input.dispatchEvent(ev);
    expect(ev.defaultPrevented).toBe(false);

    wrapper!.unmount();
    wrapper = undefined;
    const afterUnmount = new MouseEvent('contextmenu', { bubbles: true, cancelable: true });
    document.body.dispatchEvent(afterUnmount);
    expect(afterUnmount.defaultPrevented).toBe(false);
  });
});
