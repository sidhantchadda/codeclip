import type {SourceMap} from './source-links';
import type {TimedSceneDefinition} from './scene-primitives';

export interface ClipContext {
  readonly root: HTMLElement;
  readonly reducedMotion: boolean;
  readonly colors: {readonly surface: string; readonly primary: string; readonly secondary: string};
}
/** The player owns the clock. Scenes must support arbitrary forward/backward seeks. */
export interface ClipInstance {
  seek(timeMs: number): void;
  dispose(): void;
}
export interface ClipDefinition extends TimedSceneDefinition {
  readonly schemaVersion?: 1;
  readonly renderer: 'gsap';
  readonly sources?: SourceMap;
  readonly order: number;
  readonly title?: string;
  mount(context: ClipContext): ClipInstance;
}
export interface SceneBuildContext {
  readonly root: HTMLElement;
  readonly timeline: gsap.core.Timeline;
  readonly colors: ClipContext['colors'];
}
export interface SceneVisual {
  readonly title?: string;
  buildScene(context: SceneBuildContext): void;
}
// Keep old generated modules type-compatible. New generation must use buildScene.
export type GsapClipVisual = SceneVisual | Pick<ClipDefinition, 'mount' | 'title'>;
export function loadClipCatalog(modules: Record<string, unknown>): ClipDefinition[] {
  const clips = Object.entries(modules).map(([path, module]) => {
    const clip = (module as {default?: ClipDefinition})?.default;
    if (!clip || clip.renderer !== 'gsap' || typeof clip.id !== 'string' ||
        typeof clip.durationMs !== 'number' || !Number.isFinite(clip.durationMs) || clip.durationMs <= 0 ||
        typeof clip.order !== 'number' || !Array.isArray(clip.subtitles) || typeof clip.mount !== 'function') {
      throw new Error(`Invalid GSAP clip: ${path}.`);
    }
    return clip;
  });
  if (new Set(clips.map(clip => clip.id)).size !== clips.length) throw new Error('Duplicate clip id');
  return clips.sort((a,b) => a.order-b.order || a.id.localeCompare(b.id));
}
