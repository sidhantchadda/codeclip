import {installFullscreen} from './fullscreen';
import './fullscreen.css';
import {installSourceLinks} from './source-links';
import {loadClipCatalog, type ClipInstance} from './clip-contract';
import {playlist} from './playlist';
import {mountScenePrimitives, themeColor, setPlaybackTheme, type PlaybackThemeName} from './scene-primitives';
import './style.css';
import './visual-objects.css';
import narrationUrl from './narration.mp3?url';

const modules = import.meta.glob('./generated-clips/*/clip.ts', {eager: true});
const catalogById = new Map(loadClipCatalog(modules).map(clip => [clip.id, clip]));
const clips = playlist.map(id => {
  const clip = catalogById.get(id);
  if (!clip) throw new Error(`Playlist references a missing clip: ${id}`);
  return clip;
});
if (!clips.length) throw new Error('No clips available');
const player = requireElement<HTMLElement>('.player-stage');
const canvas = requireElement<HTMLElement>('.canvas');
let root = requireElement<HTMLElement>('.clip-root');
const fullscreenButton = requireElement<HTMLButtonElement>('.fullscreen-toggle');
const transportButton = requireElement<HTMLButtonElement>('.transport');
const centerButton = requireElement<HTMLButtonElement>('.center-play');
const status = requireElement<HTMLElement>('.player-status');
const audio = requireElement<HTMLAudioElement>('.narration-audio');
const progress = requireElement<HTMLInputElement>('.progress');
const elapsedLabel = requireElement<HTMLElement>('.elapsed');
const totalLabel = requireElement<HTMLElement>('.total');
const subtitle = requireElement<HTMLElement>('.subtitle-line');
const subtitleRegion = requireElement<HTMLElement>('.subtitle-region');
const settingsControl = requireElement<HTMLElement>('.settings-control');
const settingsButton = requireElement<HTMLButtonElement>('.settings-toggle');
const speedMenu = requireElement<HTMLElement>('.settings-panel');
const themeSelect = requireElement<HTMLSelectElement>('.theme-select');
const captionsButton = requireElement<HTMLButtonElement>('.captions-toggle');
// Decide once on load; fullscreen/rotation must not undo the user's CC choice.
subtitleRegion.hidden = window.matchMedia('(max-width: 700px), (hover: none) and (pointer: coarse)').matches;
captionsButton.setAttribute('aria-pressed', String(!subtitleRegion.hidden));
captionsButton.title = subtitleRegion.hidden ? 'Show subtitles' : 'Hide subtitles';
const reducedMotion = window.matchMedia('(prefers-reduced-motion: reduce)').matches;
const params = new URLSearchParams(window.location.search);
const requestedSpeed = Number(params.get('speed') ?? '1');
let speed = Number.isFinite(requestedSpeed) && requestedSpeed > 0 ? Math.min(requestedSpeed, 8) : 1;
const audioVersion = params.get('run');
const activeNarrationUrl = narrationUrl;
audio.src = audioVersion ? `${activeNarrationUrl}?run=${encodeURIComponent(audioVersion)}` : activeNarrationUrl;
audio.playbackRate = speed;
audio.preservesPitch = true;
audio.load();

const muteButton = requireElement<HTMLButtonElement>('.mute-toggle');
const volumeSlider = requireElement<HTMLInputElement>('.volume-slider');
let lastAudibleVolume = 1;
function updateVolume() {
  const muted = audio.muted || audio.volume === 0;
  muteButton.dataset.muted = String(muted);
  muteButton.setAttribute('aria-label', muted ? 'Unmute' : 'Mute');
  muteButton.title = `${muted ? 'Unmute' : 'Mute'} (M)`;
  volumeSlider.value = String(audio.muted ? 0 : audio.volume);
  volumeSlider.style.setProperty('--volume-level', `${Number(volumeSlider.value) * 100}%`);
  volumeSlider.setAttribute('aria-valuetext', `${Math.round(Number(volumeSlider.value) * 100)} percent`);
}
function toggleMute() {
  if (audio.muted || audio.volume === 0) {
    if (audio.volume === 0) audio.volume = lastAudibleVolume;
    audio.muted = false;
  } else audio.muted = true;
  updateVolume();
  revealControls();
}
muteButton.addEventListener('click', toggleMute);
volumeSlider.addEventListener('input', () => {
  audio.volume = Number(volumeSlider.value);
  audio.muted = false;
  if (audio.volume > 0) lastAudibleVolume = audio.volume;
  updateVolume();
});
audio.addEventListener('volumechange', updateVolume);
updateVolume();

let activeInstance: ClipInstance | undefined;
let disposeSourceLinks: (() => void) | undefined;
let sourcePaused = false;
let sceneIndex = 0;
let started = false;
let complete = false;
let wantsPlayback = false;
let requestVersion = 0;
let frame: number | undefined;
let scrubbing = false;
let resumeAfterScrub = false;
let hideControlsTimer: ReturnType<typeof setTimeout> | undefined;
const sceneStarts = clips.map((_, index) => clips.slice(0, index).reduce((sum, clip) => sum + clip.durationMs, 0));

const preview = requireElement<HTMLElement>('.scrub-preview');
const previewImage = requireElement<HTMLElement>('.scrub-image');
const previewTime = requireElement<HTMLElement>('.scrub-time');
let previewInstance: ClipInstance | undefined;
let previewIndex = -1;
let previewFrame: number | undefined;
let hoverX = 0;
function hidePreview() {
  if (previewFrame !== undefined) cancelAnimationFrame(previewFrame);
  previewFrame = undefined;
  preview.hidden = true;
  previewInstance?.dispose();
  previewInstance = undefined;
  previewImage.replaceChildren();
  previewIndex = -1;
}
function renderPreview() {
  previewFrame = undefined;
  const bounds = progress.getBoundingClientRect();
  const seconds = Math.max(0, Math.min(1, (hoverX - bounds.left) / bounds.width)) * duration();
  let index = 0;
  while (index + 1 < clips.length && seconds * 1000 >= sceneStarts[index + 1]!) index++;
  if (index !== previewIndex) {
    hidePreview();
    preview.hidden = false;
    const clip = clips[index]!;
    const stage = document.createElement('div');
    stage.className = 'scrub-stage';
    // Match the main canvas geometry so authored pixel measurements scale faithfully.
    const width = canvas.clientWidth;
    const height = canvas.clientHeight;
    stage.style.width = `${width}px`;
    stage.style.height = `${height}px`;
    stage.style.transform = `scale(${previewImage.clientWidth / width})`;
    const previewRoot = document.createElement('div');
    previewRoot.className = 'clip-root';
    previewRoot.dataset.clipId = clip.id;
    stage.append(previewRoot);
    previewImage.append(stage);
    previewInstance = clip.mount({root: previewRoot, reducedMotion: false,
      colors: {surface: themeColor('surface'), primary: themeColor('primary'), secondary: themeColor('secondary')}});
    previewIndex = index;
  }
  preview.hidden = false;
  previewInstance?.seek(Math.min(clips[index]!.durationMs, Math.max(0, seconds * 1000 - sceneStarts[index]!)));
  previewTime.textContent = formatTime(seconds);
  const controls = progress.parentElement!.getBoundingClientRect();
  const half = preview.offsetWidth / 2;
  preview.style.left = `${Math.max(half + 4, Math.min(controls.width - half - 4, hoverX - controls.left))}px`;
}
progress.addEventListener('pointermove', event => {
  if (event.pointerType === 'touch') return;
  hoverX = event.clientX;
  if (previewFrame === undefined) previewFrame = requestAnimationFrame(() => {
    try { renderPreview(); } catch (error) { hidePreview(); console.warn('Preview unavailable', error); }
  });
});
progress.addEventListener('pointerleave', hidePreview);
progress.addEventListener('pointercancel', hidePreview);
progress.addEventListener('blur', hidePreview);
window.addEventListener('resize', hidePreview);

function disposeScene() {
  disposeSourceLinks?.();
  disposeSourceLinks = undefined;
  activeInstance?.dispose();
  activeInstance = undefined;
}

function mountScene(poster = false) {
  disposeScene();
  const clip = clips[sceneIndex];
  if (!clip) throw new Error(`Missing clip at index ${sceneIndex}`);
  const freshRoot = document.createElement('div');
  freshRoot.className = 'clip-root';
  root.replaceWith(freshRoot);
  root = freshRoot;
  root.dataset.clipId = clip.id;
  const primitives = mountScenePrimitives(clip);
  activeInstance = clip.mount({root, reducedMotion: poster || reducedMotion, colors: primitives.colors});
  disposeSourceLinks = installSourceLinks(root, player, clip.sources ?? {}, () => {
    sourcePaused = true;
    pause();
  });
  activeInstance.seek(poster || reducedMotion ? clip.durationMs : 0);
}

const totalSeconds = clips.reduce((sum, clip) => sum + clip.durationMs, 0) / 1000;
function duration() { return Number.isFinite(audio.duration) ? audio.duration : totalSeconds; }
function formatTime(seconds: number) {
  const value = Math.max(0, Math.floor(seconds));
  return `${Math.floor(value / 60)}:${String(value % 60).padStart(2, '0')}`;
}
function updateProgress() {
  const total = duration();
  progress.max = String(total);
  progress.value = String(audio.currentTime);
  progress.style.setProperty('--progress', `${total ? audio.currentTime / total * 100 : 0}%`);
  progress.setAttribute('aria-valuetext', `${formatTime(audio.currentTime)} of ${formatTime(total)}`);
  elapsedLabel.textContent = formatTime(audio.currentTime);
  totalLabel.textContent = formatTime(total);
}

function renderTime(seconds: number) {
  const elapsed = seconds * 1000;
  let nextIndex = 0;
  while (nextIndex + 1 < clips.length && elapsed >= sceneStarts[nextIndex + 1]!) nextIndex++;
  if (nextIndex !== sceneIndex || !started) {
    sceneIndex = nextIndex;
    mountScene();
    started = true;
  }
  const localTime = Math.max(0, elapsed - sceneStarts[sceneIndex]!);
  activeInstance?.seek(Math.min(clips[sceneIndex]!.durationMs, localTime));
  // Resolve captions directly by time: timeline callbacks are not reliable when seeking backwards.
  const cue = clips[sceneIndex]!.subtitles.find(cue => localTime >= cue.startMs && localTime < cue.endMs);
  subtitle.textContent = cue?.text ?? '';
  subtitle.style.opacity = cue ? '1' : '0';
  subtitle.style.transform = 'none';
}

// Narration is the playback clock, including after seeking across scene boundaries.
function syncFrame() {
  frame = undefined;
  renderTime(audio.currentTime);
  updateProgress();
  if (audio.ended) {
    complete = true;
    wantsPlayback = false;
    updateControls();
  }
  if (wantsPlayback && !scrubbing) frame = requestAnimationFrame(syncFrame);
}

function seekTo(seconds: number) {
  const target = Math.max(0, Math.min(duration(), seconds));
  complete = target >= duration();
  audio.currentTime = target;
  renderTime(target);
  if (complete) pause();
  updateProgress();
  updateControls();
}

function revealControls() {
  player.classList.remove('controls-hidden');
  if (hideControlsTimer) clearTimeout(hideControlsTimer);
  if (wantsPlayback && !scrubbing) {
    hideControlsTimer = setTimeout(() => {
      if (!player.querySelector('.player-controls:focus-within')) player.classList.add('controls-hidden');
    }, 2500);
  }
}

function updateControls() {
  const label = wantsPlayback ? 'Pause' : complete ? 'Replay' : 'Play';
  transportButton.textContent = wantsPlayback ? '❚❚' : complete ? '↻' : '▶';
  transportButton.setAttribute('aria-label', label);
  centerButton.setAttribute('aria-label', label);
  centerButton.hidden = wantsPlayback || scrubbing || sourcePaused;
  revealControls();
  player.dataset.playback = wantsPlayback ? 'playing' : complete ? 'ended' : 'paused';
}

function pause() {
  requestVersion++;
  wantsPlayback = false;
  audio.pause();
  if (frame !== undefined) cancelAnimationFrame(frame);
  frame = undefined;
  updateControls();
}

async function play() {
  sourcePaused = false;
  const version = ++requestVersion;
  wantsPlayback = true;
  status.textContent = '';
  if (complete) {
    started = false;
    complete = false;
    sceneIndex = 0;
    audio.currentTime = 0;
  }
  updateControls();
  try {
    // Start sound from the user gesture; do not advance visuals if playback is blocked.
    audio.playbackRate = speed;
    await audio.play();
    if (version !== requestVersion) {
      if (!wantsPlayback) audio.pause();
      return;
    }
    if (!started) {
      mountScene();
      started = true;
    }
    syncFrame();
  } catch (error) {
    if (version !== requestVersion) return;
    pause();
    status.textContent = 'Could not start playback. Press Space or Play to try again.';
    console.error('Playback could not start', error);
  }
}

function togglePlayback() {
  sourcePaused = false;
  if (wantsPlayback) pause();
  else void play();
}

function requireElement<T extends Element>(selector: string): T {
  const element = document.querySelector<T>(selector);
  if (!element) throw new Error(`Player element was not found: ${selector}`);
  return element;
}

centerButton.addEventListener('click', togglePlayback);
transportButton.addEventListener('click', togglePlayback);
canvas.addEventListener('click', togglePlayback);
audio.addEventListener('ended', () => {
  if (frame !== undefined) cancelAnimationFrame(frame);
  syncFrame();
});
const toggleFullscreen = installFullscreen(player, fullscreenButton as HTMLButtonElement, revealControls);
function closeSettings(restoreFocus = false) {
  speedMenu.hidden = true;
  settingsButton.setAttribute('aria-expanded', 'false');
  if (restoreFocus) settingsButton.focus();
  revealControls();
}
const speedOptions = [...new Set([.25, .5, .75, 1, 1.25, 1.5, 1.75, 2, speed])].sort((a, b) => a - b);
const speedButtons = speedOptions.map(value => {
  const button = document.createElement('button');
  button.type = 'button';
  button.role = 'menuitemradio';
  button.textContent = value === 1 ? 'Normal' : `${value}×`;
  button.setAttribute('aria-checked', String(value === speed));
  button.tabIndex = -1;
  button.addEventListener('click', () => {
    speed = value;
    audio.playbackRate = speed;
    speedButtons.forEach((item, index) => item.setAttribute('aria-checked', String(speedOptions[index] === speed)));
    closeSettings(true);
  });
  speedMenu.append(button);
  return button;
});
settingsButton.addEventListener('click', () => {
  if (!speedMenu.hidden) { closeSettings(); return; }
  speedMenu.hidden = false;
  settingsButton.setAttribute('aria-expanded', 'true');
  speedButtons[speedOptions.indexOf(speed)]?.focus();
  revealControls();
});
speedMenu.addEventListener('keydown', event => {
  if (event.key === 'Escape') {
    event.preventDefault(); event.stopPropagation(); closeSettings(true); return;
  }
  if (event.key === 'Tab') { closeSettings(); return; }
  if (!['ArrowDown', 'ArrowUp', 'Home', 'End'].includes(event.key)) return;
  event.preventDefault();
  const current = speedButtons.indexOf(document.activeElement as HTMLButtonElement);
  const index = event.key === 'Home' ? 0 : event.key === 'End' ? speedButtons.length - 1
    : (current + (event.key === 'ArrowDown' ? 1 : -1) + speedButtons.length) % speedButtons.length;
  speedButtons[index]?.focus();
});
document.addEventListener('pointerdown', event => {
  if (!settingsControl.contains(event.target as Node)) closeSettings();
});
audio.addEventListener('loadedmetadata', () => { audio.playbackRate = speed; });

themeSelect.addEventListener('change', () => {
  hidePreview();
  const theme = themeSelect.value as PlaybackThemeName;
  setPlaybackTheme(theme);
  const wasStarted = started;
  mountScene(!wasStarted);
  if (wasStarted) renderTime(audio.currentTime);
  try { localStorage.setItem('codeclip-theme', theme); } catch { /* Storage is optional. */ }
  revealControls();
});
captionsButton.addEventListener('click', () => {
  subtitleRegion.hidden = !subtitleRegion.hidden;
  captionsButton.setAttribute('aria-pressed', String(!subtitleRegion.hidden));
  captionsButton.title = subtitleRegion.hidden ? 'Show subtitles' : 'Hide subtitles';
  revealControls();
});
progress.addEventListener('pointerdown', event => {
  if (event.button !== 0) return;
  scrubbing = true;
  resumeAfterScrub = wantsPlayback;
  pause();
  progress.setPointerCapture(event.pointerId);
});
function finishScrub() {
  if (!scrubbing) return;
  scrubbing = false;
  if (resumeAfterScrub && !complete) void play();
  else updateControls();
  resumeAfterScrub = false;
}
progress.addEventListener('pointerup', finishScrub);
progress.addEventListener('pointercancel', finishScrub);
progress.addEventListener('lostpointercapture', finishScrub);
progress.addEventListener('input', () => seekTo(Number(progress.value)));
progress.addEventListener('keydown', event => {
  if (!['ArrowLeft', 'ArrowRight', 'Home', 'End'].includes(event.key)) return;
  event.preventDefault();
  seekTo(event.key === 'Home' ? 0 : event.key === 'End' ? duration() : audio.currentTime + (event.key === 'ArrowLeft' ? -5 : 5));
});
audio.addEventListener('loadedmetadata', updateProgress);
player.addEventListener('pointermove', revealControls);
player.addEventListener('focusin', revealControls);
player.addEventListener('focusout', revealControls);
document.addEventListener('keydown', event => {
  const fullscreenKey = event.key.toLowerCase() === 'f';
  const muteKey = event.key.toLowerCase() === 'm';
  if ((event.code !== 'Space' && !fullscreenKey && !muteKey) || event.altKey || event.ctrlKey || event.metaKey) return;
  const target = event.target;
  if (target instanceof HTMLElement && target.closest('[data-source-control], .settings-control, input:not(.progress), textarea, select, [contenteditable]:not([contenteditable="false"])')) return;
  // Prevent scrolling and the focused button's synthetic click from toggling twice.
  event.preventDefault();
  if (!event.repeat) {
    if (muteKey) toggleMute();
    else if (fullscreenKey) void toggleFullscreen();
    else togglePlayback();
  }
});
// Explicit player preferences win; otherwise match the viewer's color scheme.
let initialTheme: PlaybackThemeName = matchMedia('(prefers-color-scheme: dark)').matches ? 'ocean' : 'paper';
try {
  const savedTheme = localStorage.getItem('codeclip-theme');
  if (['dark', 'ocean', 'pastel', 'paper'].includes(savedTheme ?? '')) initialTheme = savedTheme as PlaybackThemeName;
} catch { /* Storage is optional. */ }
themeSelect.value = initialTheme;
setPlaybackTheme(initialTheme);
mountScene(true);
updateControls();
updateProgress();

let canvasSize = `${canvas.clientWidth}x${canvas.clientHeight}`;
new ResizeObserver(() => {
  const next = `${canvas.clientWidth}x${canvas.clientHeight}`;
  if (next === canvasSize) return;
  canvasSize = next;
  hidePreview();
  if (started) { mountScene(); renderTime(audio.currentTime); }
  else mountScene(true);
}).observe(canvas);
