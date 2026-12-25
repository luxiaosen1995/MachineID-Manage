import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { mount } from '@vue/test-utils';
import { defineComponent, ref } from 'vue';
import BaseDialog from '@components/ui/BaseDialog.vue';
import { clickEl, clickOutsideOverlay, dialogEl, maybeDialog, pressEscape, settle } from '../helpers/dialogFixtures';

const Harness = defineComponent({
  components: { BaseDialog },
  props: {
    busy: { type: Boolean, default: false },
    preventClose: { type: Boolean, default: false },
  },
  setup() {
    const open = ref(false);
    return { open };
  },
  template: `
    <div>
      <button id="trigger-btn" @click="open = true">打开弹窗</button>
      <BaseDialog
        :open="open"
        title="测试弹窗标题"
        :busy="busy"
        :prevent-close="preventClose"
        max-width-class="max-w-xl"
        @update:open="(v) => open = v"
      >
        <template #description>第一行说明\n第二行说明</template>
        <div><button id="body-btn">正文按钮</button></div>
        <template #footer><button id="footer-btn" @click="open = false">完成</button></template>
      </BaseDialog>
    </div>
  `,
});

describe('BaseDialog radix-vue foundation', () => {
  beforeEach(() => {
    document.body.innerHTML = '';
  });
  afterEach(() => {
    document.body.innerHTML = '';
  });

  it('renders role=dialog aria-modal, h2 heading, pre-line description and focus trap entry; Esc closes and returns focus', async () => {
    const wrapper = mount(Harness, { attachTo: document.body });
    const trigger = document.querySelector('#trigger-btn') as HTMLButtonElement;
    trigger.focus();
    await clickEl(trigger);
    await settle(40);

    const dialog = dialogEl();
    expect(dialog.getAttribute('aria-modal')).toBe('true');
    const title = dialog.querySelector('h2, h3') as HTMLElement;
    expect(title).toBeTruthy();
    expect(title.textContent).toContain('测试弹窗标题');
    expect(dialog.className).toContain('max-h-[calc(100dvh-2rem)]');
    expect(dialog.className).toContain('max-w-xl');
    const desc = dialog.querySelector('p');
    expect(desc?.className).toContain('whitespace-pre-line');
    expect(desc?.className).toContain('break-words');
    expect(document.activeElement?.textContent).toContain('正文按钮');

    pressEscape();
    await settle(40);
    expect(maybeDialog()).toBeNull();
    expect(document.activeElement?.id).toBe('trigger-btn');
    wrapper.unmount();
  });

  it('blocks Esc and outside click while busy or preventClose, and closes via footer button', async () => {
    const wrapper = mount(Harness, { attachTo: document.body, props: { busy: true } });
    await clickEl(document.querySelector('#trigger-btn')!);
    await settle(40);
    expect(maybeDialog()).not.toBeNull();

    pressEscape();
    await settle(40);
    expect(maybeDialog()).not.toBeNull();

    await clickOutsideOverlay();
    expect(maybeDialog()).not.toBeNull();

    // busy modal close button disabled or blocked
    const closeX = dialogEl().querySelector('button[aria-label="关闭"]') as HTMLButtonElement | null;
    if (closeX) expect(closeX.disabled).toBe(true);
    wrapper.unmount();

    const wrapper2 = mount(Harness, { attachTo: document.body, props: { preventClose: true } });
    await clickEl(document.querySelector('#trigger-btn')!);
    await settle(40);
    await clickOutsideOverlay();
    expect(maybeDialog()).not.toBeNull();

    await clickEl(document.querySelector('#footer-btn')!);
    await settle(30);
    expect(maybeDialog()).toBeNull();
    wrapper2.unmount();
  });

  it('Tab key keeps focus inside dialog (focus trap)', async () => {
    const wrapper = mount(Harness, { attachTo: document.body });
    await clickEl(document.querySelector('#trigger-btn')!);
    await settle(40);
    const dialog = dialogEl();
    for (let i = 0; i < 8; i++) {
      document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Tab', bubbles: true, cancelable: true }));
      await settle(10);
      expect(dialog.contains(document.activeElement)).toBe(true);
    }
    wrapper.unmount();
  });
});
