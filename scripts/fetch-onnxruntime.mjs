// Linux/Windows: stage Microsoft's CPU runtime in app/resources/ort for the installer.
// StinStudio loads it at run time (`ort` `load-dynamic`) instead of linking the prebuilt `ort`
// downloads. This keeps the Linux glibc floor at 2.27 and the Windows app independent
// of DirectML and the ONNX C++ runtime at launch. Both use the same verified NuGet package.
//   node scripts/fetch-onnxruntime.mjs
import { spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { copyFile, mkdir, readFile, rm, writeFile } from 'node:fs/promises';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

// keep in step with the `api-NN` feature of `ort` in crates/rmvpe/Cargo.toml (ONNX Runtime >= 1.NN)
// 1.32 is the floor for the voicebank models (crates/voice): their newer opset
// SIGABRTs under 1.22 (M0 spike finding); `api-20` stays forward-compatible.
const VERSION = '1.32.0';
const URL = `https://api.nuget.org/v3-flatcontainer/microsoft.ml.onnxruntime/${VERSION}/microsoft.ml.onnxruntime.${VERSION}.nupkg`;
const SHA256 = 'a9150bc2992cbbb6722070da9910e1ffa989a8bfc67bdd5bb8e745ca755641db';

const windows = process.platform === 'win32';
if ((!windows && process.platform !== 'linux') || process.arch !== 'x64') {
  throw new Error(`No bundled CPU runtime for ${process.platform}/${process.arch}`);
}
const root = join(dirname(fileURLToPath(import.meta.url)), '..');
const work = join(root, 'target', 'ort-src');
const out = join(root, 'app', 'resources', 'ort');
await mkdir(work, { recursive: true });
await mkdir(out, { recursive: true });

const pkg = join(work, `onnxruntime-${VERSION}.nupkg`);
let buf;
try { buf = await readFile(pkg); } catch { buf = null; }
const sha = b => createHash('sha256').update(b).digest('hex');
if (!buf || sha(buf) !== SHA256) {
  const res = await fetch(URL);
  if (!res.ok) throw new Error(`${URL}: HTTP ${res.status}`);
  buf = Buffer.from(await res.arrayBuffer());
  if (sha(buf) !== SHA256) throw new Error(`${URL}: checksum mismatch`);
  await writeFile(pkg, buf);
}
// A .nupkg is a zip. Use the platform's archive tool and ship the upstream notices.
const platform = windows ? 'win-x64' : 'linux-x64';
const libs = windows ? ['onnxruntime.dll', 'onnxruntime_providers_shared.dll'] : ['libonnxruntime.so'];
const entries = [...libs.map(lib => `runtimes/${platform}/native/${lib}`), 'LICENSE', 'ThirdPartyNotices.txt'];
const dir = join(work, `onnxruntime-${platform}-${VERSION}`);
await rm(dir, { recursive: true, force: true });
await mkdir(dir, { recursive: true });
const result = windows
  ? spawnSync('tar.exe', ['-xf', pkg, '-C', dir, ...entries], { stdio: 'inherit' })
  : spawnSync('unzip', ['-o', pkg, ...entries, '-d', dir], { stdio: 'inherit' });
if (result.error) throw result.error;
if (result.status !== 0) throw new Error(`Cannot extract ONNX Runtime for ${platform}`);
for (const lib of libs) {
  await copyFile(join(dir, 'runtimes', platform, 'native', lib), join(out, windows ? lib : 'libonnxruntime.so.1'));
}
await copyFile(join(dir, 'LICENSE'), join(out, 'LICENSE.txt'));
await copyFile(join(dir, 'ThirdPartyNotices.txt'), join(out, 'ThirdPartyNotices.txt'));
console.log(`ONNX Runtime ${VERSION} -> ${out}`);
