const REACT_STORAGE_KEY = 'cx-visualizer-react-to-music';

function loadReactToMusic(): boolean {
  try {
    const raw = localStorage.getItem(REACT_STORAGE_KEY);
    if (raw === '0' || raw === 'false') return false;
  } catch {
    // Sin localStorage (tests/SSR)
  }
  return true;
}

class VisualizerPrefsStore {
  reactToMusic = $state<boolean>(loadReactToMusic());

  setReactToMusic(enabled: boolean): void {
    this.reactToMusic = enabled;
    try {
      localStorage.setItem(REACT_STORAGE_KEY, enabled ? '1' : '0');
    } catch {
      // Sin localStorage
    }
  }
}

export const visualizerPrefs = new VisualizerPrefsStore();
