import { DOMWrapper } from '@vue/test-utils';

export function buttonEl(text: string): HTMLButtonElement {
  const btn = Array.from(document.querySelectorAll('button')).find((b) => (b.textContent || '').includes(text));
  if (!btn) throw new Error('button not found: ' + text);
  return btn;
}

export async function clickEl(el: Element): Promise<void> {
  await new DOMWrapper(el).trigger('click');
}

export { clickOutsideOverlay, dialogEl, maybeDialog, pressEscape, settle } from './dom';
