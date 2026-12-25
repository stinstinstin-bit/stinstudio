// Regenerates Nebula's sound map (ui/src/data/nebula.json): every factory sound is rendered
// offline through the engine, measured, ranked against the others and placed on a seeded map.
// Run it after a factory preset, a StinStudio Instruments instrument or a Resonator preset changes
// (a test fails until you do):
//   node scripts/nebula-data.mjs [--kits target/keys-kits] [--clips DIR] [--partial]
// --kits: the instrument recordings, as `node scripts/keys-kits.mjs` downloads them.
// --clips: also write level-matched blind-listening clips (see the generator).
// --partial: map what loads even when some recordings are missing (otherwise nothing is written).
import { spawnSync } from 'node:child_process';
import { mkdirSync, writeFileSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';

const root = join(dirname(fileURLToPath(import.meta.url)), '..');
const args = process.argv.slice(2);
const opt = name => { const i = args.indexOf(name); return i >= 0 ? args[i + 1] : undefined; };

// the Resonator presets are defined in the UI: load them the way the app does
const { createServer } = await import(pathToFileURL(resolve(root, 'ui/node_modules/vite/dist/node/index.js')).href);
const vite = await createServer({ root: join(root, 'ui'), configFile: false, logLevel: 'error', server: { middlewareMode: true, hmr: false }, appType: 'custom', optimizeDeps: { noDiscovery: true, include: [] } });
let presets;
try {
  const { RES_PRESETS } = await vite.ssrLoadModule('/src/lib/resonator.ts');
  // `state` as JSON text: the generator hashes exactly what the UI hashes (ui/src/state/nebula.ts)
  presets = RES_PRESETS.map(p => ({ name: p.name, genre: p.genre, state: JSON.stringify(p.state) }));
} finally { await vite.close(); }
const tmp = join(root, 'target', 'nebula');
mkdirSync(tmp, { recursive: true });
writeFileSync(join(tmp, 'resonator.json'), JSON.stringify(presets));

const run = ['run', '--release', '-p', 'wave-engine', '--example', 'nebula_gen', '--',
  '--kits', opt('--kits') ?? join(root, 'target', 'keys-kits'),
  '--resonator', join(tmp, 'resonator.json'),
  '--out', join(root, 'ui', 'src', 'data', 'nebula.json'),
  ...(opt('--clips') ? ['--clips', opt('--clips')] : []),
  ...(opt('--seed') ? ['--seed', opt('--seed')] : []),
  ...(args.includes('--partial') ? ['--partial'] : [])];
const r = spawnSync('cargo', run, { cwd: root, stdio: 'inherit' });
process.exit(r.status ?? 1);
