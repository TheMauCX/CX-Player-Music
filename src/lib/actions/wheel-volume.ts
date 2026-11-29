/**
 * Acción de Svelte: ajusta el volumen (0..100) con la rueda del ratón sobre un elemento.
 *
 * Rueda hacia arriba sube el volumen, hacia abajo lo baja. Con `Shift` el paso es de 1 punto
 * para un ajuste fino. El listener es no pasivo para poder evitar el scroll de la página.
 */

export interface WheelVolumeOptions {
  /** Volumen actual (0..100). */
  value: number;
  /** Recibe el nuevo volumen (0..100) ya limitado al rango. */
  onChange?: (volume: number) => void;
  /** Puntos de volumen por muesca de rueda (por defecto 5). */
  step?: number;
}

/** Calcula el volumen resultante tras un evento de rueda; devuelve `null` si no hay cambio. */
export function computeWheelVolume(value: number, deltaY: number, step = 5): number | null {
  if (deltaY === 0 || !Number.isFinite(deltaY)) return null;
  const direction = deltaY < 0 ? 1 : -1;
  const next = Math.min(100, Math.max(0, Math.round(value + direction * step)));
  return next === Math.round(value) ? null : next;
}

export function wheelVolume(node: HTMLElement, initial: WheelVolumeOptions) {
  let options = initial;
  // Valor optimista: varias muescas seguidas llegan antes de que el padre re-renderice.
  let current = initial.value;

  const handleWheel = (event: WheelEvent) => {
    event.preventDefault();
    const step = event.shiftKey ? 1 : (options.step ?? 5);
    const next = computeWheelVolume(current, event.deltaY, step);
    if (next === null) return;
    current = next;
    options.onChange?.(next);
  };

  node.addEventListener('wheel', handleWheel, { passive: false });

  return {
    update(next: WheelVolumeOptions) {
      options = next;
      current = next.value;
    },
    destroy() {
      node.removeEventListener('wheel', handleWheel);
    },
  };
}
