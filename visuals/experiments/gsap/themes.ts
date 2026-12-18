export type PlaybackThemeName = 'dark' | 'ocean' | 'pastel' | 'paper';
export type ThemeColorRole = 'background' | 'surface' | 'text' | 'muted' | 'primary' | 'secondary' | 'shadow';

export const VISUAL_OBJECT_NAMES = ['surface', 'highlight', 'secondary', 'connector', 'muted'] as const;
export type VisualObjectName = typeof VISUAL_OBJECT_NAMES[number];
export interface VisualObjectStyle {
  readonly background: string;
  readonly color: string;
  readonly border: string;
  readonly shadow: string;
}

/** Objects own appearance, while the animator owns dimensions, layout, and motion. */
function visualObjects(flat: boolean): Record<VisualObjectName, VisualObjectStyle> {
  const surface = flat ? 'var(--scene-surface)' : 'linear-gradient(145deg, var(--scene-surface), var(--scene-background))';
  const raised = flat ? 'none' : '0 10px 28px color-mix(in srgb, var(--scene-shadow) 20%, transparent)';
  return {
    surface: {background: surface, color: 'var(--scene-text)', border: 'var(--scene-line)', shadow: raised},
    highlight: {background: flat ? 'var(--scene-surface)' : 'linear-gradient(135deg, var(--scene-primary-faint), var(--scene-surface))', color: 'var(--scene-primary)', border: 'var(--scene-primary)', shadow: flat ? 'none' : '0 0 22px var(--scene-primary-soft)'},
    secondary: {background: flat ? 'var(--scene-surface)' : 'linear-gradient(135deg, var(--scene-secondary-faint), var(--scene-surface))', color: 'var(--scene-secondary)', border: 'var(--scene-secondary)', shadow: flat ? 'none' : '0 0 16px var(--scene-secondary-faint)'},
    connector: {background: 'var(--scene-primary)', color: 'var(--scene-primary)', border: 'var(--scene-primary)', shadow: flat ? 'none' : '0 0 8px var(--scene-primary-soft)'},
    muted: {background: flat ? 'var(--scene-background)' : 'var(--scene-surface)', color: 'var(--scene-muted)', border: 'var(--scene-line)', shadow: 'none'},
  };
}

export interface PlaybackTheme {
  readonly visualObjects: Record<VisualObjectName, VisualObjectStyle>;
  readonly colors: Record<ThemeColorRole, string>;
  /** Optional CSS gradient layer. Omit for a flat background without ambient decoration. */
  readonly backgroundGradient?: string;
  readonly shadows: {
    /** Multiplies scene shadow opacity. Zero disables token-based scene shadows. */
    readonly sceneStrength: number;
    /** Complete CSS shadows: use 'none' to disable either. */
    readonly player: string;
    readonly playButton: string;
  };
  readonly subtitles: {readonly color: string; readonly textShadow: string};
}

const COLORS = {
  dark: {background:'#070b0a', surface:'#15251f', text:'#f3f6f4', muted:'#9aafa5', primary:'#8df5c2', secondary:'#ffad5c', shadow:'#000000'},
  // Keep stored IDs compatible with existing videos; labels are Dark / Paper.
  ocean: {background:'#0c0e10', surface:'#131619', text:'#f2f4ee', muted:'#a3aaa6', primary:'#d1fa7c', secondary:'#e8833d', shadow:'#000000'},
  pastel: {background:'#f7f8f2', surface:'#edf0e7', text:'#1e2920', muted:'#617264', primary:'#456418', secondary:'#a44912', shadow:'#344a3b'},
  paper: {background:'#fffdf8', surface:'#ffffff', text:'#41443b', muted:'#727667', primary:'#ed7014', secondary:'#477f9e', shadow:'#756d5d'},
} satisfies Record<PlaybackThemeName, Record<ThemeColorRole, string>>;

const backgroundGradient = 'radial-gradient(ellipse at 50% 40%, color-mix(in srgb, var(--scene-primary) 10%, transparent), transparent 65%)';
const darkShadows = {sceneStrength: 1, player: '0 16px 64px rgba(0,0,0,.35)', playButton: 'none'};
const darkSubtitles = {color: '#ffffff', textShadow: '0 2px 4px #000, 0 0 12px rgba(0,0,0,.9)'};

/** One place to choose each theme's colors, shadow treatments, and caption styling. */
export const PLAYBACK_THEMES: Record<PlaybackThemeName, PlaybackTheme> = {
  dark: {visualObjects: visualObjects(false), colors: COLORS.dark, backgroundGradient, shadows: {...darkShadows}, subtitles: {...darkSubtitles}},
  ocean: {visualObjects: visualObjects(true), colors: COLORS.ocean, shadows: {sceneStrength: 0, player: 'none', playButton: 'none'}, subtitles: {color: COLORS.ocean.text, textShadow: 'none'}},
  pastel: {
    visualObjects: {
      ...visualObjects(true),
      highlight: {background: '#e1edc9', color: 'var(--scene-text)', border: 'var(--scene-primary)', shadow: 'none'},
      secondary: {background: '#f4e5d6', color: 'var(--scene-text)', border: 'var(--scene-secondary)', shadow: 'none'},
      connector: {background: 'var(--scene-primary)', color: 'var(--scene-text)', border: 'var(--scene-primary)', shadow: 'none'},
    },
    colors: COLORS.pastel,
    shadows: {sceneStrength: 0, player: 'none', playButton: 'none'},
    subtitles: {color: COLORS.pastel.text, textShadow: 'none'},
  },
  paper: {
    visualObjects: visualObjects(true),
    colors: COLORS.paper,
    shadows: {sceneStrength: .3, player: '0 10px 36px rgba(90,80,60,.1)', playButton: '0 2px 12px rgba(90,80,60,.1)'},
    subtitles: {color: COLORS.paper.text, textShadow: '0 1px 2px rgba(250,247,239,.9), 0 0 5px rgba(250,247,239,.8)'},
  },
} satisfies Record<PlaybackThemeName, PlaybackTheme>;

export function resolveThemeColor(theme: PlaybackTheme, role: ThemeColorRole, alpha = 1): string {
  const hex = theme.colors[role];
  const rgb = [1, 3, 5].map(offset => parseInt(hex.slice(offset, offset + 2), 16));
  const strength = role === 'shadow' ? theme.shadows.sceneStrength : 1;
  const opacity = Math.max(0, Math.min(1, alpha * strength));
  return `rgba(${rgb.join(',')},${opacity})`;
}

export function resolveBackdrop(theme: PlaybackTheme): string {
  return theme.backgroundGradient
    ? `${theme.backgroundGradient}, ${theme.colors.background}`
    : theme.colors.background;
}
