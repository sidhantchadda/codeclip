import {updateScene, clearSceneUpdates, setSceneDuration} from './scene-updates';
import {gsap} from 'gsap';
import type {ClipContext, ClipInstance, GsapClipVisual} from './clip-contract';

/** Adapt new scene builders to the established player contract. */
export function mountVisual(visual: GsapClipVisual, context: ClipContext, durationMs: number): ClipInstance {
  if (!('buildScene' in visual)) return visual.mount(context);
  const root = context.root.ownerDocument.createElement('div');
  root.style.cssText = 'position:absolute;inset:0';
  context.root.append(root);
  setSceneDuration(root, durationMs / 1000);
  let timeline!: gsap.core.Timeline;
  // Context owns only animations created while this scene is built, never global animations.
  const scope = gsap.context(() => {}, root);
  let disposed = false;
  const dispose = () => {
    if (disposed) return;
    disposed = true;
    clearSceneUpdates(root);
    try { scope.revert(); } finally { root.remove(); }
  };
  try {
    scope.add(() => {
      timeline = gsap.timeline({paused: true});
      visual.buildScene({root, timeline, colors: context.colors});
    });
    const seek = (timeMs: number) => {
      if (disposed) return;
      const time = context.reducedMotion ? durationMs : Number.isNaN(timeMs) ? 0 : timeMs;
      timeline.seek(Math.max(0, Math.min(durationMs, time)) / 1000, true);
      updateScene(root);
    };
    seek(0);
    return {seek, dispose};
  } catch (error) {
    dispose();
    throw error;
  }
}
