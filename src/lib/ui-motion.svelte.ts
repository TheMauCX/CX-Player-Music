const STORAGE_KEY = 'cx-ui-fluid-animations';

function loadFluidMotion(): boolean {
  try {
    const raw = localStorage.getItem(STORAGE_KEY);
    if (raw === '0' || raw === 'false') return false;
  } catch {
    // Sin localStorage (SSR/tests)
  }
  return true;
}

function applyDomAttr(enabled: boolean): void {
  if (typeof document === 'undefined') return;
  document.documentElement.dataset.uiMotion = enabled ? 'fluid' : 'off';
}

class UiMotionStore {
  enabled = $state<boolean>(loadFluidMotion());

  constructor() {
    applyDomAttr(this.enabled);
  }

  setEnabled(next: boolean): void {
    this.enabled = next;
    applyDomAttr(next);
    try {
      localStorage.setItem(STORAGE_KEY, next ? '1' : '0');
    } catch {
      // Sin localStorage
    }
  }
}

export const uiMotionStore = new UiMotionStore();
