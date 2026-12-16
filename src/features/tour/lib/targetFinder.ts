export interface HighlightRect {
  top: number;
  left: number;
  width: number;
  height: number;
  right: number;
  bottom: number;
}

export function findTargetElement(selector: string): HTMLElement | null {
  if (typeof document === 'undefined' || !selector) return null;
  const parts = selector
    .split(',')
    .map((s) => s.trim())
    .filter(Boolean);

  for (const part of parts) {
    try {
      const candidates = Array.from(document.querySelectorAll<HTMLElement>(part));
      const visible = candidates.find((el) => {
        const style = window.getComputedStyle(el);
        if (style.display === 'none' || style.visibility === 'hidden') return false;
        const rect = el.getBoundingClientRect();
        return rect.width > 0 && rect.height > 0;
      });
      if (visible) return visible;
    } catch {
      // Ignore malformed selectors
    }
  }
  return null;
}

export function getElementHighlightRect(
  el: HTMLElement,
  padding = 8
): HighlightRect {
  const rect = el.getBoundingClientRect();
  const top = Math.max(4, rect.top - padding);
  const left = Math.max(4, rect.left - padding);
  const right = Math.min(window.innerWidth - 4, rect.right + padding);
  const bottom = Math.min(window.innerHeight - 4, rect.bottom + padding);
  return {
    top,
    left,
    width: Math.max(0, right - left),
    height: Math.max(0, bottom - top),
    right,
    bottom,
  };
}

export function scrollElementIntoViewIfNeeded(el: HTMLElement): void {
  try {
    const rect = el.getBoundingClientRect();
    const headerBuffer = 84;
    const footerBuffer = 48;
    const isOutOfView =
      rect.top < headerBuffer || rect.bottom > window.innerHeight - footerBuffer;
    if (isOutOfView && typeof el.scrollIntoView === 'function') {
      el.scrollIntoView({ behavior: 'smooth', block: 'center', inline: 'nearest' });
    }
  } catch {
    // Ignore jsdom or detached node errors
  }
}
