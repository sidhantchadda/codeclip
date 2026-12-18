import {PLAYBACK_THEMES, resolveThemeColor, resolveBackdrop, type PlaybackThemeName, type ThemeColorRole} from './themes';

export type SceneThemeName = 'dark';

export interface SubtitleCue {
  readonly startMs: number;
  readonly endMs: number;
  readonly text: string;
}

/** Every animation must declare these values, even before strict enforcement lands. */
export interface TimedSceneDefinition {
  readonly id: string;
  readonly durationMs: number;
  readonly theme: SceneThemeName;
  readonly subtitles: readonly SubtitleCue[];
}

interface SceneTheme {
  readonly background: string;
  readonly backdrop: string;
  readonly surface: string;
  readonly text: string;
  readonly muted: string;
  readonly primary: SceneColorRamp;
  readonly secondary: SceneColorRamp;
  readonly line: string;
}

interface SceneColorRamp {
  readonly faint: string;
  readonly soft: string;
  readonly base: string;
  readonly strong: string;
  readonly ink: string;
  readonly glow: string;
}

export type {PlaybackThemeName, ThemeColorRole} from './themes';
let activeTheme: PlaybackThemeName = 'paper';

export function themeColor(role: ThemeColorRole, alpha = 1): string {
  return resolveThemeColor(PLAYBACK_THEMES[activeTheme], role, alpha);
}

export function setPlaybackTheme(name: PlaybackThemeName) {
  activeTheme = name;
  applyTheme();
}

function colorRamp(role: 'primary' | 'secondary'): SceneColorRamp {
  return {base: themeColor(role), faint: themeColor(role, .08), soft: themeColor(role, .24),
    strong: themeColor(role), ink: themeColor('background'), glow: themeColor(role, .48)};
}

function currentTheme(): SceneTheme {
  return {...PLAYBACK_THEMES[activeTheme].colors,
    backdrop: resolveBackdrop(PLAYBACK_THEMES[activeTheme]),
    primary: colorRamp('primary'), secondary: colorRamp('secondary'), line: themeColor('text', .18)};
}

export function mountScenePrimitives(definition: TimedSceneDefinition) {
  validateDefinition(definition);
  const theme = applyTheme();
  document.documentElement.dataset.sceneId = definition.id;
  document.documentElement.dataset.sceneDurationMs = String(definition.durationMs);

  return {
    colors: {
      surface: theme.surface,
      primary: theme.primary.base,
      secondary: theme.secondary.base,
    },
  };
}

function applyTheme() {
  const theme = currentTheme();
  const root = document.documentElement;
  root.dataset.theme = activeTheme;
  const settings = PLAYBACK_THEMES[activeTheme];
  for (const [object, style] of Object.entries(settings.visualObjects)) {
    for (const [property, value] of Object.entries(style)) {
      root.style.setProperty(`--visual-${object}-${property}`, value);
    }
  }
  root.style.setProperty('--scene-decoration-visibility', settings.backgroundGradient ? 'visible' : 'hidden');
  root.style.setProperty('--player-shadow', settings.shadows.player);
  root.style.setProperty('--play-button-shadow', settings.shadows.playButton);
  root.style.setProperty('--subtitle-color', settings.subtitles.color);
  root.style.setProperty('--subtitle-shadow', settings.subtitles.textShadow);
  root.style.setProperty('--scene-shadow', themeColor('shadow'));
  root.style.setProperty('--scene-background', theme.background);
  root.style.setProperty('--scene-backdrop', theme.backdrop);
  root.style.setProperty('--scene-surface', theme.surface);
  root.style.setProperty('--scene-text', theme.text);
  root.style.setProperty('--scene-muted', theme.muted);
  root.style.setProperty('--scene-line', theme.line);
  applyColorRamp(root, 'primary', theme.primary);
  applyColorRamp(root, 'secondary', theme.secondary);
  return theme;
}

function applyColorRamp(root: HTMLElement, name: 'primary' | 'secondary', ramp: SceneColorRamp) {
  root.style.setProperty(`--scene-${name}-faint`, ramp.faint);
  root.style.setProperty(`--scene-${name}-soft`, ramp.soft);
  root.style.setProperty(`--scene-${name}`, ramp.base);
  root.style.setProperty(`--scene-${name}-strong`, ramp.strong);
  root.style.setProperty(`--scene-${name}-ink`, ramp.ink);
  root.style.setProperty(`--scene-${name}-glow`, ramp.glow);
}

function validateDefinition(definition: TimedSceneDefinition) {
  if (!Number.isFinite(definition.durationMs) || definition.durationMs <= 0) {
    throw new Error(`Scene '${definition.id}' must have a positive durationMs`);
  }
  for (const cue of definition.subtitles) {
    if (cue.startMs < 0 || cue.endMs <= cue.startMs || cue.endMs > definition.durationMs) {
      throw new Error(`Scene '${definition.id}' has a subtitle cue outside its duration`);
    }
  }
}
