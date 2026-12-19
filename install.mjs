// Install a matching engine and player without copying any generated clips.
import {execFileSync} from 'node:child_process';
import {cp, lstat, mkdir, mkdtemp, readlink, rename, rm, symlink} from 'node:fs/promises';
import {homedir} from 'node:os';
import {join, resolve} from 'node:path';
import {fileURLToPath} from 'node:url';
import {stagePlayer} from './visuals/player-files.mjs';

const root = fileURLToPath(new URL('.', import.meta.url));
const prefix = resolve(process.env.PREFIX || join(homedir(), '.local'));
const bin = join(prefix, 'bin', 'codeclip');
const lib = join(prefix, 'libexec');
const dest = join(lib, 'codeclip');
const target = '../libexec/codeclip/codeclip';
const exists = path => lstat(path).catch(e => {if (e.code !== 'ENOENT') throw e;});
const previous = await exists(bin);
if (previous && (!previous.isSymbolicLink() || await readlink(bin) !== target)) {
  throw new Error('Refusing to overwrite ' + bin + '. Set PREFIX to a different location.');
}
if (!previous && await exists(dest)) throw new Error('Unmanaged directory at ' + dest);
function run(command, args, cwd) {
  execFileSync(command, args, {cwd, stdio:'inherit'});
}
await mkdir(lib, {recursive:true});
await mkdir(join(prefix, 'bin'), {recursive:true});
const stage = await mkdtemp(join(lib, '.install-'));
const bundle = join(stage, 'bundle');
const visuals = join(bundle, 'visuals');
const backup = join(stage, 'backup');
try {
  await stagePlayer(visuals);
  for (const file of ['local.mjs','player-files.mjs','player-build.mjs','package.json','pnpm-lock.yaml','pnpm-workspace.yaml']) {
    await cp(join(root, 'visuals', file), join(visuals, file));
  }
  run('pnpm', ['install','--frozen-lockfile','--ignore-scripts','--prod=false'], visuals);
  run('node', ['local.mjs','prepare',join(stage,'probe')], visuals);
  const build = resolve(root, process.env.CARGO_TARGET_DIR || 'target');
  run('cargo', ['build','--locked','--release','--bin','codeclip','--target-dir',build], root);
  await cp(join(build,'release','codeclip'), join(bundle,'codeclip'));
  if (previous) await rename(dest, backup);
  try {
    await rename(bundle, dest);
    if (!previous) await symlink(target, bin);
  } catch (error) {
    if (previous) await rename(backup, dest);
    throw error;
  }
  console.log('Installed ' + bin);
  console.log('Get started: ' + bin + ' generate --help');
} finally {
  if (await exists(backup) && !await exists(dest)) console.error('Previous installation saved at ' + backup);
  else await rm(stage, {recursive:true,force:true});
}
