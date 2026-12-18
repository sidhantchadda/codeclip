import {existsSync} from 'node:fs';
import {access, symlink, writeFile} from 'node:fs/promises';
import {join} from 'node:path';
import {fileURLToPath} from 'node:url';
import {buildStandalonePlayer, stagePlayer} from './player-build.mjs';

const [, , action, workspace, output] = process.argv;
if (action === 'prepare') {
  const modules = fileURLToPath(new URL('./node_modules', import.meta.url));
  await access(join(modules, 'typescript/bin/tsc'));
  await access(join(modules, 'gsap/package.json'));
  await stagePlayer(workspace);
  await symlink(modules, join(workspace, 'node_modules'), 'junction');
} else if (action === 'export') {
  const harness = join(workspace, 'experiments/gsap');
  const html = await buildStandalonePlayer(harness, {wav: existsSync(join(harness, 'narration.wav'))});
  await writeFile(output, html, {flag: 'wx'});
} else {
  throw new Error('Expected prepare or export');
}
