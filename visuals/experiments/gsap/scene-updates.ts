// Deterministic derived geometry, evaluated after GSAP has rendered the requested time.
const durations = new WeakMap<HTMLElement, number>();
export function setSceneDuration(root: HTMLElement, seconds: number): void { durations.set(root, seconds); }
export function sceneDuration(root: HTMLElement): number | undefined { return durations.get(root); }
const updates = new WeakMap<HTMLElement, Set<() => void>>();
export function onSceneSeek(root: HTMLElement, update: () => void): void {
  let callbacks = updates.get(root);
  if (!callbacks) updates.set(root, callbacks = new Set());
  callbacks.add(update);
}
export function updateScene(root: HTMLElement): void { updates.get(root)?.forEach(update => update()); }
export function clearSceneUpdates(root: HTMLElement): void { updates.delete(root); durations.delete(root); }
