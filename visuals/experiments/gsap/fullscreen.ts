/** Shared by newly built players and the compatibility patch for saved videos. */
export function installFullscreen(player: HTMLElement, button: HTMLButtonElement, reveal = () => {}) {
  installCaptionLayout(player);
  let expanded = false;
  const embedded = window.parent !== window;
  document.documentElement.classList.toggle('embedded-player', embedded);
  const show = (value: boolean) => {
    expanded = value;
    player.classList.toggle('is-expanded', value);
    document.documentElement.classList.toggle('player-expanded', value);
    button.setAttribute('aria-label', value ? 'Exit fullscreen' : 'Enter fullscreen');
    button.title = value ? 'Exit fullscreen' : 'Enter fullscreen';
    button.querySelector('path')?.setAttribute('d', value ? 'M3 8h5V3m8 0v5h5M8 21v-5H3m18 0h-5v5' : 'M8 3H3v5m13-5h5v5M3 16v5h5m13-5v5h-5');
    reveal();
  };
  const notify = () => { if (embedded) parent.postMessage({ type: 'codeclip:fullscreen', expanded }, '*'); };
  const exit = async () => {
    show(false); notify();
    if (document.fullscreenElement === player) await document.exitFullscreen().catch(() => {});
  };
  const toggle = async () => {
    if (expanded || document.fullscreenElement === player) { await exit(); return; }
    show(true); notify();
    // The page expands the iframe as a fallback for iPhone and restricted browsers.
    try { if (document.fullscreenEnabled) await player.requestFullscreen(); } catch { /* Keep viewport fallback. */ }
  };
  button.addEventListener('click', event => { event.stopImmediatePropagation(); void toggle(); }, true);
  document.addEventListener('fullscreenchange', () => { show(document.fullscreenElement === player); notify(); });
  window.addEventListener('message', event => {
    if (event.source === parent && event.data?.type === 'codeclip:exit-fullscreen') void exit();
  });
  document.addEventListener('keydown', event => {
    if (event.key === 'Escape' && expanded) { event.stopImmediatePropagation(); void exit(); }
  }, true);
  return toggle;
}

/** Keep mobile captions close to the picture edge or immediately above the scrubber. */
export function installCaptionLayout(player: HTMLElement) {
  if (player.dataset.captionLayout === 'v1') return;
  player.dataset.captionLayout = 'v1';
  const controls = player.querySelector<HTMLElement>('.player-controls');
  const progress = player.querySelector<HTMLElement>('.progress');
  if (!controls) return;
  const style = document.createElement('style');
  style.textContent = `
    @media (pointer: coarse), (max-width: 700px) {
      .player-stage .subtitle-region { bottom:var(--mobile-caption-bottom,64px)!important; padding:0 14px!important; }
      .player-stage .subtitle-safe-area { padding:0!important; }
      .player-stage.controls-hidden .subtitle-region { bottom:max(6px,env(safe-area-inset-bottom))!important; }
    }
  `;
  document.head.append(style);
  const measure = () => {
    const stage = player.getBoundingClientRect();
    const top = (progress || controls).getBoundingClientRect().top;
    player.style.setProperty('--mobile-caption-bottom', `${Math.max(6, stage.bottom - top + 4)}px`);
  };
  const observer = new ResizeObserver(measure);
  observer.observe(player); observer.observe(controls);
  if (progress) observer.observe(progress);
  measure();
}
