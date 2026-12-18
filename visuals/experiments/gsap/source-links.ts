/** Host-owned source navigation. Generated visuals declare IDs, never destinations. */
export type SourceDestination =
  | {kind: 'local-file'; path: string; start_line: number; end_line: number}
  | {kind: 'https'; url: string};
export interface SourceEntry {
  label: string;
  display_path: string;
  revision?: string | null;
  destination: SourceDestination;
}
export type SourceMap = Record<string, SourceEntry>;

export function sourceHref(source: SourceEntry): string | undefined {
  const d = source?.destination;
  if (d?.kind === 'https') {
    try {
      const url = new URL(d.url);
      if (url.protocol === 'https:' && !url.username && !url.password) return url.href;
    } catch { /* Invalid destinations are not interactive. */ }
  }
  if (d?.kind === 'local-file') {
    if (typeof d.path !== 'string' || /[\x00-\x1f\x7f]/.test(d.path) ||
        !Number.isSafeInteger(d.start_line) || d.start_line < 1 ||
        !Number.isSafeInteger(d.end_line) || d.end_line < d.start_line) return;
    const path = d.path.replace(/\\/g, '/');
    if (!(path.startsWith('/') && !path.startsWith('//')) && !/^[A-Za-z]:\//.test(path)) return;
    if (path.split('/').some(part => part === '..' || part === '.')) return;
    const encoded = path.split('/').map((part, index) =>
      index === 0 && /^[A-Za-z]:$/.test(part) ? part : encodeURIComponent(part)).join('/');
    return `vscode://file/${encoded}:${d.start_line}:1`;
  }
}

export function resolveSources(ids: string, sources: SourceMap): SourceEntry[] {
  return [...new Set(ids.split(/\s+/).filter(Boolean))]
    .filter(id => Object.hasOwn(sources, id))
    .map(id => sources[id]!).filter(source => Boolean(sourceHref(source)));
}

/** Compact display only; navigation always uses the original registry destination. */
export function sourceDisplay(source: SourceEntry) {
  const parts = source.display_path.replace(/\\/g, '/').split('/').filter(Boolean);
  const filename = parts.pop() || source.label;
  const directory = parts.length > 2 ? `…/${parts.slice(-2).join('/')}` : parts.join('/');
  const chars = Array.from(directory);
  const compactDirectory = chars.length > 36 ? `…${chars.slice(-35).join('')}` : directory;
  const d = source.destination;
  if (d.kind === 'local-file') {
    const lines = d.start_line === d.end_line ? `L${d.start_line}` : `L${d.start_line}–${d.end_line}`;
    return {filename, directory: compactDirectory, lines, full: `${source.display_path}:${d.start_line}–${d.end_line}`};
  }

  let label = 'Web';
  let range = '';
  try {
    const url = new URL(d.url);
    if (url.protocol === 'https:' && url.hostname === 'github.com' && !url.username && !url.password) {
      label = 'GitHub';
      const anchor = /^#L([1-9][0-9]*)(?:-L([1-9][0-9]*))?$/.exec(url.hash);
      if (anchor) {
        const [, start, end] = anchor;
        range = end && start !== end ? `L${start}–${end}` : `L${start}`;
      }
    }
  } catch { /* Keep the generic label for invalid URLs. */ }
  return {
    filename, directory: compactDirectory,
    lines: range ? `${label} · ${range}` : label,
    full: range ? `${source.display_path}:${range}` : source.display_path,
  };
}

export function navigateSource(source: SourceEntry) {
  const href = sourceHref(source);
  if (!href) return;
  const link = document.createElement('a');
  link.href = href;
  // Never navigate the player iframe itself, including for editor protocols.
  // Chromium otherwise replaces the sandboxed player with a blocked document.
  link.target = '_blank';
  link.rel = 'noopener noreferrer';
  document.body.append(link);
  link.click(); // Synchronous, within the viewer's click/key gesture.
  link.remove();
}

export function installSourceLinks(
  root: HTMLElement,
  host: HTMLElement,
  sources: SourceMap,
  pause: () => void,
  openSource: (source: SourceEntry) => void = navigateSource,
): () => void {
  installEditorPicker();
  let chooser: HTMLElement | undefined;
  let trigger: HTMLElement | undefined;
  const warnings = new Set<string>();
  const close = (restoreFocus = false) => {
    chooser?.remove();
    chooser = undefined;
    if (restoreFocus) trigger?.focus();
  };
  const decorate = () => {
    // Do not trust model-authored anchors, including javascript: URLs.
    for (const anchor of root.querySelectorAll('a[href]')) anchor.removeAttribute('href');
    for (const element of root.querySelectorAll<HTMLElement>('[data-source-ids]')) {
      const ids = element.dataset.sourceIds ?? '';
      for (const id of ids.split(/\s+/).filter(Boolean)) {
        if ((!Object.hasOwn(sources, id) || !sourceHref(sources[id]!)) && !warnings.has(id)) {
          console.warn('Codeclip ignored invalid source reference', id);
          warnings.add(id);
        }
      }
      const entries = resolveSources(ids, sources);
      if (!entries.length) {
        if (element.dataset.sourceControl) {
          element.removeAttribute('role'); element.removeAttribute('tabindex');
          element.removeAttribute('aria-label'); element.removeAttribute('title'); element.removeAttribute('aria-haspopup');
          delete element.dataset.sourceControl;
        }
        continue;
      }
      element.dataset.sourceControl = 'true';
      element.setAttribute('role', 'button');
      element.setAttribute('aria-haspopup', 'dialog');
      element.tabIndex = 0;
      const label = entries.length === 1 ? `View source: ${entries[0]!.label}` : `View ${entries.length} code sources`;
      element.setAttribute('aria-label', label);
      element.title = entries.map(s => sourceDisplay(s).full).join('\n');
    }
  };
  const activate = (element: HTMLElement) => {
    const entries = resolveSources(element.dataset.sourceIds ?? '', sources);
    if (!entries.length) return false;
    pause();
    close();
    trigger = element;
    chooser = document.createElement('div');
    chooser.className = 'source-chooser';
    chooser.dataset.sourceControl = 'true';
    chooser.setAttribute('role', 'dialog');
    chooser.setAttribute('aria-label', 'Code sources');
    const header = document.createElement('div');
    header.className = 'source-chooser-header';
    const heading = document.createElement('strong');
    heading.textContent = entries.length === 1 ? 'Source' : `Sources · ${entries.length}`;
    const dismiss = document.createElement('button');
    dismiss.type = 'button'; dismiss.className = 'source-chooser-close';
    dismiss.textContent = '×'; dismiss.setAttribute('aria-label', 'Close sources');
    dismiss.addEventListener('click', () => close(true));
    header.append(heading, dismiss);
    chooser.append(header);
    const list = document.createElement('div');
    list.className = 'source-chooser-list';
    for (const entry of entries) {
      const display = sourceDisplay(entry);
      const button = document.createElement('button');
      button.type = 'button'; button.className = 'source-chooser-item';
      button.title = display.full;
      button.setAttribute('aria-label', `Open ${display.full}`);
      const name = document.createElement('span');
      name.className = 'source-chooser-name'; name.textContent = display.filename;
      const lines = document.createElement('span');
      lines.className = 'source-chooser-lines'; lines.textContent = display.lines;
      const directory = document.createElement('span');
      directory.className = 'source-chooser-directory';
      directory.textContent = display.directory || entry.label;
      button.append(name, lines, directory);
      button.addEventListener('click', event => {
        event.stopPropagation();
        openSource(entry);
        close(true);
      });
      list.append(button);
    }
    chooser.append(list);
    chooser.addEventListener('click', event => event.stopPropagation());
    chooser.addEventListener('keydown', event => {
      event.stopPropagation();
      if (event.key === 'Escape') { event.preventDefault(); close(true); }
    });
    host.append(chooser);
    chooser.querySelector<HTMLButtonElement>('.source-chooser-item')?.focus();
    return true;
  };
  const handle = (event: Event) => {
    if (event instanceof KeyboardEvent && (event.repeat || !['Enter', ' '].includes(event.key))) return;
    const element = event.target instanceof Element ? event.target.closest<HTMLElement>('[data-source-control][data-source-ids]') : null;
    if (element && root.contains(element)) {
      event.preventDefault();
      event.stopPropagation();
      activate(element);
    }
  };
  const dismissOutside = (event: Event) => {
    if (chooser && event.target instanceof Node && !chooser.contains(event.target) && !trigger?.contains(event.target)) close();
  };
  decorate();
  const observer = new MutationObserver(decorate);
  observer.observe(root, {subtree: true, childList: true, attributes: true, attributeFilter: ['data-source-ids', 'href']});
  root.addEventListener('click', handle, true);
  root.addEventListener('keydown', handle, true);
  host.addEventListener('pointerdown', dismissOutside);
  return () => {
    observer.disconnect(); close();
    root.removeEventListener('click', handle, true);
    root.removeEventListener('keydown', handle, true);
    host.removeEventListener('pointerdown', dismissOutside);
  };
}

export type Editor = 'vscode' | 'cursor' | 'pycharm' | 'intellij';

/** Convert a validated source URI without losing escaped paths or line coordinates. */
export function editorHref(href: string, editor: Editor): string {
  const match = href.match(/^(?:vscode|cursor):\/\/file\/(.+):(\d+):(\d+)$/);
  if (!match) return href;
  if (editor === 'vscode' || editor === 'cursor') return href.replace(/^(?:vscode|cursor):/, `${editor}:`);
  const scheme = editor === 'pycharm' ? 'pycharm' : 'idea';
  return `${scheme}://open?file=${encodeURIComponent(decodeURIComponent(match[1]!))}&line=${match[2]}&column=${match[3]}`;
}

export function installEditorPicker() {
  if (document.documentElement.dataset.codeclipEditorPicker) return;
  document.documentElement.dataset.codeclipEditorPicker = 'true';
  let editor: Editor | null = null, ready = false;
  let pendingHref: string | undefined, dialog: HTMLDialogElement | HTMLDivElement | undefined;
  let message: HTMLElement | undefined, error = '';
  const valid = (value: unknown): value is Editor => value === 'vscode' || value === 'cursor' || value === 'pycharm' || value === 'intellij';
  const title = (value: Editor | null) => value ? ({vscode:'VS Code',cursor:'Cursor',pycharm:'PyCharm',intellij:'IntelliJ IDEA'}[value]) : 'Choose editor';
  const settings = document.querySelector<HTMLElement>('.settings-panel');
  const control = document.createElement('button');
  control.type = 'button'; control.role = 'menuitem'; control.dataset.sourceControl = 'true';
  const update = () => {
    control.textContent = `IDE support · ${title(editor)} ›`;
    if (message) message.textContent = error || (!ready ? 'Loading your preference…' : !editor ? 'Remembered for your next source link.' : '');
    if (message) message.hidden = !message.textContent;
    dialog?.querySelectorAll<HTMLButtonElement>('[data-editor]').forEach(button => button.setAttribute('aria-pressed', String(button.dataset.editor === editor)));
  };
  const ask = (value?: Editor) => {
    error = '';
    try {
      if (value) localStorage.setItem('codeclip.editor', value);
      const saved = localStorage.getItem('codeclip.editor'); editor = valid(saved) ? saved : null;
    } catch { editor = value ?? editor; error = 'Your browser cannot save this preference. It will last for this video.'; }
    ready = true;
    update();
  };
  const close = () => { if (dialog instanceof HTMLDialogElement) dialog.close(); dialog?.remove(); dialog = undefined; message = undefined; pendingHref = undefined; };
  const open = (href: string, value: Editor) => {
    const link = document.createElement('a'); link.href = editorHref(href, value);
    link.target = '_blank'; link.rel = 'noopener noreferrer'; document.body.append(link); link.click(); link.remove();
  };
  function show(href?: string, inline = false) {
    close(); pendingHref = href;
    if (settings && !inline) settings.hidden = true;
    if (!inline) document.querySelector('.settings-toggle')?.setAttribute('aria-expanded','false');
    if (!inline) document.querySelector<HTMLAudioElement>('.narration-audio')?.pause();
    dialog = inline ? document.createElement('div') : document.createElement('dialog'); dialog.className = 'editor-picker'; dialog.dataset.sourceControl = 'true';
    dialog.setAttribute('aria-label', 'Open sources in your editor');
    const bar = document.createElement('div'); bar.className = 'editor-picker-bar';
    const label = document.createElement('span'); label.textContent = 'Open with';
    const dismiss = document.createElement('button'); dismiss.type = 'button'; dismiss.className = 'editor-picker-close'; dismiss.textContent = '×'; dismiss.setAttribute('aria-label', 'Close editor picker'); dismiss.addEventListener('click', close);
    bar.append(label, dismiss);
    message = document.createElement('p'); message.className = 'editor-picker-note'; message.role = 'status';
    const choices = document.createElement('div'); choices.className = 'editor-picker-choices';
    for (const value of ['vscode','cursor','pycharm','intellij'] as const) {
      const button = document.createElement('button'); button.type = 'button'; button.dataset.editor = value;
      button.setAttribute('aria-label', title(value));
      const icon = document.createElement('span'); icon.className = 'editor-picker-icon'; icon.setAttribute('aria-hidden','true');
      icon.textContent = title(value).charAt(0);
      const name = document.createElement('span'); name.className = 'editor-picker-name'; name.textContent = title(value);
      const check = document.createElement('span'); check.className = 'editor-picker-check'; check.setAttribute('aria-hidden','true'); check.textContent = '✓';
      button.append(icon, name, check);
      button.addEventListener('click', () => {
        editor = value; ready = true; const destination = pendingHref; pendingHref = undefined;
        ask(value);
        // Launch synchronously from this explicit gesture; never await the API first.
        if (destination) open(destination, value);
      });
      choices.append(button);
    }
    dialog.append(bar, choices, message);
    dialog.addEventListener('click', event => event.stopPropagation());
    dialog.addEventListener('keydown', event => event.stopPropagation());
    dialog.addEventListener('cancel', close);
    if (inline && settings) { settings.append(dialog); bar.hidden = true; }
    else { (document.querySelector('.player-stage') ?? document.body).append(dialog); (dialog as HTMLDialogElement).showModal(); }
    update();
    if (!ready) ask();
  }
  if (settings) {
    const toggle = document.querySelector<HTMLButtonElement>('.settings-toggle');
    const speeds = document.createElement('button');
    speeds.type = 'button'; speeds.role = 'menuitem'; speeds.className = 'settings-category';
    control.className = 'settings-category'; control.dataset.setting = 'editor'; speeds.dataset.setting = 'speed';
    const back = document.createElement('button');
    back.type = 'button'; back.className = 'settings-back'; back.role = 'menuitem';
    let view = 'root';
    const buttons = () => Array.from(settings.querySelectorAll<HTMLButtonElement>('button')).filter(button => button.getClientRects().length > 0);
    const navigate = (next: string, focus = true) => {
      close(); view = next; settings.dataset.view = next;
      settings.setAttribute('aria-label', next === 'root' ? 'Playback settings' : next === 'speed' ? 'Playback speed' : 'IDE support');
      const audio = document.querySelector<HTMLAudioElement>('.narration-audio');
      speeds.textContent = `Playback speed · ${audio?.playbackRate || 1}× ›`;
      back.textContent = next === 'speed' ? '‹ Playback speed' : '‹ IDE support';
      if (next === 'editor') show(undefined, true);
      if (focus) buttons()[0]?.focus();
    };
    control.addEventListener('click', event => { event.stopPropagation(); navigate('editor'); });
    speeds.addEventListener('click', event => { event.stopPropagation(); navigate('speed'); });
    back.addEventListener('click', event => { event.stopPropagation(); navigate('root'); });
    settings.prepend(back); settings.prepend(control); settings.prepend(speeds);
    navigate('root', false);
    // Capture the gear before saved players' original flat-menu handler runs.
    toggle?.addEventListener('click', event => {
      event.preventDefault(); event.stopImmediatePropagation();
      settings.hidden = !settings.hidden;
      toggle.setAttribute('aria-expanded', String(!settings.hidden));
      if (!settings.hidden) navigate('root');
    }, true);
    settings.addEventListener('keydown', event => {
      if (['Escape','ArrowLeft'].includes(event.key) && view !== 'root') {
        event.preventDefault(); event.stopImmediatePropagation(); navigate('root'); return;
      }
      if (event.key === 'Escape' || event.key === 'Tab') {
        event.stopImmediatePropagation(); settings.hidden = true; toggle?.setAttribute('aria-expanded', 'false');
        if (event.key === 'Escape') { event.preventDefault(); toggle?.focus(); }
        return;
      }
      if (!['ArrowDown','ArrowUp','Home','End'].includes(event.key)) return;
      event.preventDefault(); event.stopImmediatePropagation();
      const items = buttons();
      const current = items.indexOf(document.activeElement as HTMLButtonElement);
      const index = event.key === 'Home' ? 0 : event.key === 'End' ? items.length - 1 : (current + (event.key === 'ArrowDown' ? 1 : -1) + items.length) % items.length;
      items[index]?.focus();
    }, true);
  }
  const style = document.createElement('style');
  style.textContent = `.settings-panel[data-view]{width:280px;max-width:calc(100vw - 32px)}.settings-panel[data-view] .settings-heading{display:none}.settings-panel[data-view="root"] > button:not(.settings-category),.settings-panel[data-view="root"] > .editor-picker,.settings-panel[data-view="speed"] > .settings-category,.settings-panel[data-view="editor"] > button:not(.settings-back){display:none}.settings-panel[data-view] .settings-category::before,.settings-panel[data-view] .settings-back::before,.settings-panel[data-view] .editor-picker button::before{display:none}.settings-panel[data-view] .settings-category{padding:12px 10px}.settings-panel[data-view="root"] .settings-category{display:flex;align-items:center;gap:10px}.settings-panel[data-view] .settings-category::before{content:"";display:block;width:18px;height:18px;flex:0 0 18px;background:currentColor;opacity:.8;mask:var(--settings-icon) center/contain no-repeat;-webkit-mask:var(--settings-icon) center/contain no-repeat}[data-setting="speed"]{--settings-icon:url("data:image/svg+xml,%3Csvg%20xmlns%3D%22http%3A%2F%2Fwww.w3.org%2F2000%2Fsvg%22%20viewBox%3D%220%200%2024%2024%22%20fill%3D%22none%22%20stroke%3D%22black%22%20stroke-width%3D%221.7%22%20stroke-linecap%3D%22round%22%20stroke-linejoin%3D%22round%22%3E%3Ccircle%20cx%3D%2212%22%20cy%3D%2212%22%20r%3D%229%22%2F%3E%3Cpath%20d%3D%22m12%2012%204-4M12%205v1M5%2012h1M18%2012h1%22%2F%3E%3Ccircle%20cx%3D%2212%22%20cy%3D%2212%22%20r%3D%221%22%2F%3E%3C%2Fsvg%3E")} [data-setting="editor"]{--settings-icon:url("data:image/svg+xml,%3Csvg%20xmlns%3D%22http%3A%2F%2Fwww.w3.org%2F2000%2Fsvg%22%20viewBox%3D%220%200%2024%2024%22%20fill%3D%22none%22%20stroke%3D%22black%22%20stroke-width%3D%221.7%22%20stroke-linecap%3D%22round%22%20stroke-linejoin%3D%22round%22%3E%3Crect%20x%3D%223%22%20y%3D%224%22%20width%3D%2218%22%20height%3D%2216%22%20rx%3D%222%22%2F%3E%3Cpath%20d%3D%22m9%209-3%203%203%203m6-6%203%203-3%203%22%2F%3E%3C%2Fsvg%3E")} .settings-panel[data-view] .settings-back{padding:10px;border-bottom:1px solid var(--scene-line,#555);margin-bottom:6px}.settings-panel[data-view] > .editor-picker{position:static;width:100%;padding:0;border:0;box-shadow:none;background:transparent;max-height:none;overflow:visible}.settings-panel[data-view] .editor-picker-bar[hidden]{display:none}.editor-picker{box-sizing:border-box;width:min(328px,calc(100vw - 32px));max-height:calc(100dvh - 24px);overflow:auto;padding:10px;border:1px solid var(--scene-line,#555);border-radius:14px;background:var(--scene-surface,#191b1c);color:var(--scene-text,#eee);font:14px system-ui,sans-serif;box-shadow:0 16px 64px #0004}.editor-picker::backdrop{background:#0005}.editor-picker-bar{display:flex;align-items:center;justify-content:space-between;padding:2px 4px 10px 10px;font-size:12px;font-weight:500;opacity:.75}.editor-picker button{cursor:pointer;font:500 14px system-ui;color:inherit;border:0;background:transparent}.editor-picker .editor-picker-close{font-size:24px;line-height:1;width:28px;height:28px;border-radius:6px;padding:0}.editor-picker-choices{display:grid;gap:3px}.editor-picker-choices button{display:flex;align-items:center;gap:12px;width:100%;padding:10px;border-radius:9px;text-align:left;transition:background .12s ease}.editor-picker button:hover,.editor-picker button[aria-pressed=true]{background:color-mix(in srgb,var(--scene-text,#eee) 7%,transparent)}.editor-picker button:focus-visible{outline:2px solid var(--scene-primary,#aaa);outline-offset:-2px}.editor-picker-icon{display:grid;place-items:center;flex-shrink:0;width:30px;height:30px}.editor-picker-icon img{display:block;width:30px;height:30px;object-fit:contain}.editor-picker-icon .editor-icon-light{display:none}:is([data-theme="paper"],[data-theme="pastel"]) .editor-picker-icon .editor-icon-dark{display:none}:is([data-theme="paper"],[data-theme="pastel"]) .editor-picker-icon .editor-icon-light{display:block}.editor-picker-name{flex:1}.editor-picker-check{visibility:hidden;font-size:16px;color:var(--scene-primary,currentColor)}.editor-picker button[aria-pressed=true] .editor-picker-check{visibility:visible}.editor-picker .editor-picker-note{margin:10px 10px 4px;font-size:11px;line-height:1.4;opacity:.65;min-height:16px}@media(prefers-reduced-motion:reduce){.editor-picker-choices button{transition:none}}`;
  document.head.append(style);
  document.addEventListener('click', event => {
    const link = event.target instanceof Element ? event.target.closest<HTMLAnchorElement>('a') : null;
    if (!link || !/^(vscode|cursor):\/\/file\//.test(link.href)) return;
    if (!editor || !ready) { event.preventDefault(); event.stopImmediatePropagation(); show(link.href); return; }
    link.href = editorHref(link.href, editor); link.target = '_blank'; link.rel = 'noopener noreferrer';
  }, true);
  ask();
}
