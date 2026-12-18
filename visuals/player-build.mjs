// The source checkout may also contain previous runs. Only stage trusted player files.
import {readFile, realpath} from 'node:fs/promises';
import {join} from 'node:path';
export {stagePlayer} from './player-files.mjs';
import {build} from 'vite';
import {viteSingleFile} from 'vite-plugin-singlefile';

export async function buildStandalonePlayer(harness, {wav = false} = {}) {
  harness = await realpath(harness);
  await build({
    configFile: false, envFile: false, root: harness, publicDir: false, logLevel: 'silent',
    // Keep the hosted MP3 player unchanged. Local Apple speech is PCM WAV.
    resolve: wav ? {alias: {'./narration.mp3?url': './narration.wav?url'}} : {},
    css: {postcss: {plugins: []}},
    plugins: [viteSingleFile()],
    build: {outDir: 'dist', emptyOutDir: true, assetsInlineLimit: 100 * 1024 * 1024},
  });
  const html = await readFile(join(harness, 'dist/index.html'), 'utf8');
  if (!html.includes('<head>') || !html.includes(wav ? 'data:audio/wav;base64,' : 'data:audio/mpeg;base64,') ||
      /<script[^>]+src=|<link[^>]+stylesheet[^>]+href=/i.test(html)) {
    throw new Error('The player did not bundle all required assets');
  }
  const policy = "default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; img-src data:; media-src data:; connect-src 'none'; base-uri 'none'; form-action 'none'";
  return html.replace('<head>', `<head><meta http-equiv="Content-Security-Policy" content="${policy}"><meta name="referrer" content="no-referrer">`);
}
