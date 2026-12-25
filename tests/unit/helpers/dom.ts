import { DOMWrapper } from '@vue/test-utils';

export function bodyText(): string {
  return document.body.textContent || '';
}

export function allButtons(root: ParentNode = document.body): HTMLButtonElement[] {
  return Array.from(root.querySelectorAll('button'));
}

export function findButton(
  match: string | RegExp,
  root: ParentNode = document.body
): HTMLButtonElement | undefined {
  const buttons = allButtons(root);
  const textOf = (b: HTMLButtonElement) => (b.textContent || '').replace(/\s+/g, ' ').trim();
  if (typeof match === 'string') {
    return buttons.find((b) => textOf(b) === match) || buttons.find((b) => textOf(b).includes(match));
  }
  return buttons.find((b) => match.test(textOf(b)));
}

export function findInDialog(match: string | RegExp): HTMLButtonElement | undefined {
  const dialog = dialogEl();
  if (!dialog) return undefined;
  return findButton(match, dialog);
}

export function dialogEl(): HTMLElement {
  const el = document.querySelector('[role="dialog"]') as HTMLElement | null;
  if (!el) throw new Error('No dialog role element found in document');
  return el;
}

export function maybeDialog(): HTMLElement | null {
  return document.querySelector('[role="dialog"]');
}

export function pressEscape(): void {
  document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true, cancelable: true }));
}

export async function clickOutsideOverlay(): Promise<void> {
  const overlay = document.querySelector('[data-testid="dialog-overlay"]') as HTMLElement | null;
  if (!overlay) throw new Error('Dialog overlay not found');
  overlay.dispatchEvent(new MouseEvent('pointerdown', { bubbles: true, cancelable: true }));
  await settle(40);
}

export function settle(ms = 25): Promise<void> {
  return new Promise((resolve) => setTimeout(resolve, ms));
}

export async function setInputValue(el: Element, value: string): Promise<void> {
  await new DOMWrapper(el).setValue(value);
}

export async function clickEl(el: Element | undefined): Promise<void> {
  if (!el) throw new Error('Element to click not found');
  await new DOMWrapper(el).trigger('click');
}
