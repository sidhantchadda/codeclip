// This allowlist also keeps prior generations and dev fixtures out of local installs.
import {cp, mkdir} from 'node:fs/promises';
import {join} from 'node:path';
import {fileURLToPath} from 'node:url';

export async function stagePlayer(destination, source = fileURLToPath(new URL('.', import.meta.url))) {
  const player = 'experiments/gsap';
  await mkdir(join(destination, player, 'toolkit'), {recursive: true});
  for (const file of ['tsconfig.json', 'tsconfig.experiment.json']) {
    await cp(join(source, file), join(destination, file));
  }
  for (const file of [
    'index.html', 'main.ts', 'clip-contract.ts', 'scene-lifecycle.ts', 'scene-updates.ts',
    'scene-primitives.ts', 'source-links.ts', 'themes.ts', 'style.css', 'visual-objects.css',
    'fullscreen.ts', 'fullscreen.css', 'toolkit/index.ts',
  ]) {
    await cp(join(source, player, file), join(destination, player, file));
  }
}
