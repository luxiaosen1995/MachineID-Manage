import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { flushPromises, mount } from '@vue/test-utils';
import { createPinia, setActivePinia } from 'pinia';
import App from '@/App.vue';
import { useDialogStore } from '@stores/dialog';
import { useMachineIdStore } from '@stores/machineId';

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }));
vi.mock('@tauri-apps/plugin-clipboard-manager', () => ({ writeText: vi.fn() }));
vi.mock('@tauri-apps/plugin-dialog', () => ({ open: vi.fn(), save: vi.fn() }));
import { invoke } from '@tauri-apps/api/core';
const mockedInvoke = vi.mocked(invoke);
const A = '550E8400-E29B-41D4-A716-446655440000';

describe('App startup and recovery interface', () => {
  beforeEach(() => {
    setActivePinia(createPinia());
    vi.clearAllMocks();
  });
  afterEach(() => vi.restoreAllMocks());

  it('shows a read-only recovery warning for inconsistent state and acknowledges only after user closes it', async () => {
    const report = {
      operationId: 'op_recovery',
      kind: 'replace' as const,
      status: 'inconsistent' as const,
      wasInterrupted: true,
      originalGuid: A,
      targetGuid: '12345678-1234-4234-8234-123456789012',
      currentGuid: '11111111-2222-4333-8444-555555555555',
      backupId: 'op_recovery_pre',
      message: '当前值不一致',
      reportedAt: 1,
    };
    mockedInvoke.mockImplementation(async (command) => {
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
          return { success: true, guid: report.currentGuid, source: 'HKLM\\Cryptography' };
        case 'get_app_version':
          return '2.2.0';
        case 'get_recovery_status_command':
          return report;
        case 'list_backups':
          return { success: true, backups: [], count: 0 };
        case 'acknowledge_recovery_command':
          return { success: true };
        default:
          throw new Error(`unexpected command: ${String(command)}`);
      }
    });

    const wrapper = mount(App, {
      global: { stubs: { Teleport: true } },
      attachTo: document.body,
    });
    await flushPromises();

    const dialog = useDialogStore();
    expect(dialog.alertVisible).toBe(true);
    expect(dialog.alertConfig.title).toBe('检测到未完成的机器码操作');
    expect(dialog.alertConfig.message).toContain('--restore op_recovery_pre');
    expect(dialog.alertConfig.message).toContain(report.currentGuid);
    expect(useMachineIdStore().recoveryReport).not.toBeNull();

    const acknowledge = wrapper.findAll('button').find((button) => button.text() === '确定')!;
    await acknowledge.trigger('click');
    await flushPromises();
    expect(mockedInvoke).toHaveBeenCalledWith('acknowledge_recovery_command');
    expect(useMachineIdStore().recoveryReport).toBeNull();

    // Context menu is suppressed on regular content but preserved in inputs.
    const plain = new MouseEvent('contextmenu', { bubbles: true, cancelable: true });
    wrapper.element.dispatchEvent(plain);
    expect(plain.defaultPrevented).toBe(true);
    const input = document.createElement('input');
    document.body.appendChild(input);
    const inputEvent = new MouseEvent('contextmenu', { bubbles: true, cancelable: true });
    input.dispatchEvent(inputEvent);
    expect(inputEvent.defaultPrevented).toBe(false);
    wrapper.unmount();
  });
});
