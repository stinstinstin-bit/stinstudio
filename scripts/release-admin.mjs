#!/usr/bin/env node
// Release housekeeping run by GitHub Actions (docs/releasing.md):
//
//   node scripts/release-admin.mjs updater-copies <tag>
//     Uploads an `updater-` copy of every installer people also download by hand (the same
//     signed bytes, no rebuild), checks the copies match, and points latest.json at them, so
//     manual downloads and in-app updates have separate download counters.
//
//   node scripts/release-admin.mjs publish-windows <tag> <setup.exe> <body.md>
//     Publishes the Authenticode-signed Windows installer: creates the release (title and body
//     as tauri-action writes them) when it does not exist yet, uploads the installer and its
//     minisign `.sig`, and adds it to latest.json. Used instead of tauri-action on Windows when
//     SignPath signing is on, because the installer is signed after it is built.
//
//   node scripts/release-admin.mjs stats <dir>
//     Writes today's statistics into <dir> (a checkout of the `stats` branch).
//
//   node scripts/release-admin.mjs retention <policy.json> <dir> [--apply]
//     Prints, or with --apply carries out, the release retention policy. Needs today's snapshot
//     in <dir> (written by `stats` just before) holding every release it deletes, and logs each
//     deletion to <dir>/deletions.csv.
//
// Talks to GitHub with GITHUB_TOKEN (or GH_TOKEN); uploads and downloads go through the `gh` CLI.
import { execFileSync } from 'node:child_process';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, renameSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { basename, join } from 'node:path';
import {
  downloadRows,
  isSharedInstaller,
  mergeHistory,
  retentionPlan,
  rewriteManifest,
  snapshot,
  updaterCopyName,
  upsertCsv,
  withWindowsInstaller,
} from './release-tools.mjs';

const STATS_README = `# StinStudio release statistics

Written once a day by \`.github/workflows/release-stats.yml\` on \`main\` from GitHub's public
counters (nothing is collected from the app). Counts are cumulative; a day's change is the
difference from the day before.

* \`repo.csv\`: stars and forks.
* \`downloads.csv\`: downloads per release, channel and platform.
* \`daily/<date>.json\`: every asset of every release that day.
* \`history.json\`: the last counts of every release ever seen, including deleted ones
  (\`deleted_at\`), and their lifetime totals.
* \`deletions.csv\`: releases the retention policy deleted, with their final counts.

Channels: \`manual\` installers people downloaded; \`update\` packages installed copies downloaded
(\`updater-\` copies and the macOS \`.app.tar.gz\`); \`shared\` installers of releases before the
updater copies existed, which count both; \`manifest\` \`latest.json\`, fetched by every update
check (its counter restarts when a release re-uploads it); \`signature\` \`.sig\` files;
\`resource\` models and other files the app downloads.

A manual download is not a unique installation, and an update download is not a finished update.
`;

const REPO =process.env.GITHUB_REPOSITORY || 'stinstinstin-bit/stinstudio';
const TOKEN = process.env.GITHUB_TOKEN || process.env.GH_TOKEN;

async function api(path, init = {}) {
  // a network failure ("fetch failed": typically a keep-alive connection that went stale while
  // a long `gh release upload` blocked this process) is retried; an HTTP error answer is not
  for (let attempt = 1; ; attempt++) {
    try {
      return await apiOnce(path, init);
    } catch (e) {
      if (!(e instanceof TypeError) || attempt >= 4) throw e;
      console.log(`${init.method ?? 'GET'} ${path}: ${e.message}, retrying (${attempt})`);
      await new Promise(r => setTimeout(r, 2000 * attempt));
    }
  }
}

async function apiOnce(path, init) {
  const res = await fetch(`https://api.github.com/repos/${REPO}${path}`, {
    ...init,
    headers: {
      accept: 'application/vnd.github+json',
      'x-github-api-version': '2022-11-28',
      ...(TOKEN ? { authorization: `Bearer ${TOKEN}` } : {}),
      ...init.headers,
    },
  });
  if (!res.ok) throw new Error(`${init.method ?? 'GET'} ${path}: ${res.status} ${await res.text()}`);
  return res.status === 204 ? null : res.json();
}

async function allReleases() {
  const out = [];
  for (let page = 1; ; page++) {
    const batch = await api(`/releases?per_page=100&page=${page}`);
    out.push(...batch);
    if (batch.length < 100) return out;
  }
}

function gh(...args) {
  return execFileSync('gh', args, { stdio: ['ignore', 'pipe', 'inherit'], encoding: 'utf8', env: { ...process.env, GH_REPO: REPO } });
}

async function manifestOf(tag) {
  const dir = mkdtempSync(join(tmpdir(), 'manifest-'));
  gh('release', 'download', tag, '--pattern', 'latest.json', '--dir', dir);
  return JSON.parse(readFileSync(join(dir, 'latest.json'), 'utf8'));
}

async function updaterCopies(tag) {
  if (!tag) throw new Error('usage: updater-copies <tag>');
  let release = await api(`/releases/tags/${encodeURIComponent(tag)}`);
  const names = () => release.assets.map(a => a.name);
  const work = mkdtempSync(join(tmpdir(), 'updater-'));
  for (const a of release.assets.filter(a => isSharedInstaller(a.name))) {
    const copy = updaterCopyName(a.name);
    if (names().includes(copy)) {
      console.log(`${copy}: already there`);
      continue;
    }
    console.log(`${copy}: copying ${a.name} (${(a.size / 1e6).toFixed(1)} MB)`);
    gh('release', 'download', tag, '--pattern', a.name, '--dir', work);
    renameSync(join(work, a.name), join(work, copy));
    gh('release', 'upload', tag, join(work, copy));
  }
  release = await api(`/releases/tags/${encodeURIComponent(tag)}`);
  const byName = new Map(release.assets.map(a => [a.name, a]));
  for (const a of release.assets.filter(a => isSharedInstaller(a.name))) {
    const c = byName.get(updaterCopyName(a.name));
    const same = c && c.size === a.size && (!a.digest || !c.digest || a.digest === c.digest);
    if (!same) throw new Error(`${updaterCopyName(a.name)} differs from ${a.name}`);
  }
  if (!byName.has('latest.json')) {
    console.log('no latest.json in this release: nothing to point at the copies');
    return;
  }
  const manifest = await manifestOf(tag);
  const rewritten = rewriteManifest(manifest, names());
  if (JSON.stringify(rewritten) === JSON.stringify(manifest)) {
    console.log('latest.json already points at the updater copies');
    return;
  }
  writeFileSync(join(work, 'latest.json'), JSON.stringify(rewritten, null, 2));
  gh('release', 'upload', tag, join(work, 'latest.json'), '--clobber');
  for (const [k, e] of Object.entries(rewritten.platforms)) console.log(`latest.json ${k} → ${e.url}`);
}

async function publishWindows(tag, installer, bodyPath) {
  if (!tag || !installer || !bodyPath) throw new Error('usage: publish-windows <tag> <setup.exe> <body.md>');
  const sigPath = `${installer}.sig`;
  if (!existsSync(installer) || !existsSync(sigPath)) throw new Error(`${installer} or its .sig is missing`);
  const body = readFileSync(bodyPath, 'utf8');
  let release;
  try {
    release = await api(`/releases/tags/${encodeURIComponent(tag)}`);
  } catch (e) {
    if (!/: 404 /.test(e.message)) throw e;
    console.log(`${tag}: creating the release`);
    release = await api('/releases', {
      method: 'POST',
      body: JSON.stringify({
        tag_name: tag,
        target_commitish: process.env.GITHUB_SHA,
        name: `StinStudio ${tag}`,
        body,
        draft: false,
        prerelease: false,
      }),
    });
  }
  gh('release', 'upload', tag, installer, sigPath, '--clobber');
  const name = basename(installer);
  const url = `https://github.com/${REPO}/releases/download/${tag}/${encodeURIComponent(name)}`;
  const work = mkdtempSync(join(tmpdir(), 'windows-'));
  const previous = release.assets.some(a => a.name === 'latest.json') ? await manifestOf(tag) : null;
  const manifest = withWindowsInstaller(previous, {
    version: tag.replace(/^v/, ''),
    notes: body,
    pubDate: new Date().toISOString(),
    url,
    signature: readFileSync(sigPath, 'utf8').trim(),
  });
  writeFileSync(join(work, 'latest.json'), JSON.stringify(manifest, null, 2));
  gh('release', 'upload', tag, join(work, 'latest.json'), '--clobber');
  console.log(`${tag}: ${name} published, latest.json windows-x86_64 → ${url}`);
}

async function stats(dir) {
  if (!dir) throw new Error('usage: stats <dir>');
  const date = new Date().toISOString().slice(0, 10);
  const snap = snapshot(date, await api(''), await allReleases());
  mkdirSync(join(dir, 'daily'), { recursive: true });
  writeFileSync(join(dir, 'daily', `${date}.json`), JSON.stringify(snap, null, 2) + '\n');
  const historyPath = join(dir, 'history.json');
  const history = existsSync(historyPath) ? JSON.parse(readFileSync(historyPath, 'utf8')) : null;
  writeFileSync(historyPath, JSON.stringify(mergeHistory(history, snap), null, 2) + '\n');
  const csv = (name, header, rows) => {
    const p = join(dir, name);
    writeFileSync(p, upsertCsv(existsSync(p) ? readFileSync(p, 'utf8') : '', header, date, rows));
  };
  writeFileSync(join(dir, 'README.md'), STATS_README);
  csv('repo.csv', 'date,stars,forks',[`${date},${snap.repo.stars},${snap.repo.forks}`]);
  csv('downloads.csv', 'date,tag,channel,platform,downloads', downloadRows(snap));
  for (const [channel, t] of Object.entries(snap.totals)) console.log(`${channel}: ${t.total}`, t.platforms);
  console.log(`stars ${snap.repo.stars}, forks ${snap.repo.forks}`);
}

async function retention(policyPath, dir, apply) {
  if (!policyPath || !dir) throw new Error('usage: retention <policy.json> <dir> [--apply]');
  const policy = JSON.parse(readFileSync(policyPath, 'utf8'));
  const releases = await allReleases();
  const latest = await api('/releases/latest');
  const manifest = latest.assets.some(a => a.name === 'latest.json') ? await manifestOf(latest.tag_name) : null;
  const plan = retentionPlan(releases, policy, { latestTag: latest.tag_name, manifest });
  for (const k of plan.keep) console.log(`keep   ${k.tag} (${k.reason})`);
  for (const r of plan.remove) console.log(`delete ${r.tag}`);
  if (!plan.remove.length) return;
  if (!apply || policy.enabled === false) {
    console.log(policy.enabled === false ? 'retention is off in the policy: nothing deleted' : 'plan only: nothing deleted');
    return;
  }
  const date = new Date().toISOString().slice(0, 10);
  const snapPath = join(dir, 'daily', `${date}.json`);
  if (!existsSync(snapPath)) throw new Error(`no snapshot for ${date} in ${dir}: run stats first`);
  const snap = JSON.parse(readFileSync(snapPath, 'utf8'));
  const logPath = join(dir, 'deletions.csv');
  const header = 'date,tag,manual,update,shared,manifest,signature,other';
  let log = existsSync(logPath) ? readFileSync(logPath, 'utf8') : header + '\n';
  for (const r of plan.remove) {
    const final = snap.releases.find(s => s.tag === r.tag);
    if (!final) throw new Error(`${r.tag} is not in today's snapshot: refusing to delete it`);
    const sum = c => final.assets.filter(a => a.channel === c).reduce((n, a) => n + a.downloads, 0);
    // the release only: its git tag stays
    await api(`/releases/${r.id}`, { method: 'DELETE' });
    log += [date, r.tag, ...['manual', 'update', 'shared', 'manifest', 'signature', 'other'].map(sum)].join(',') + '\n';
    writeFileSync(logPath, log);
    console.log(`deleted ${r.tag}`);
  }
}

const [cmd, ...args] = process.argv.slice(2);
const commands = {
  'updater-copies': () => updaterCopies(args[0]),
  'publish-windows': () => publishWindows(args[0], args[1], args[2]),
  stats: () => stats(args[0]),
  retention: () => retention(args[0], args[1], args.includes('--apply')),
};
if (!commands[cmd]) {
  console.error('usage: release-admin.mjs updater-copies <tag> | publish-windows <tag> <setup.exe> <body.md> | stats <dir> | retention <policy.json> <dir> [--apply]');
  process.exit(2);
}
commands[cmd]().catch(e => {
  console.error(e.message);
  process.exit(1);
});
