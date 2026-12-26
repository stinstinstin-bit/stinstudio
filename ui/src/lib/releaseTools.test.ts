import { describe, expect, it } from 'vitest';
import {
  channelOf,
  downloadRows,
  mergeHistory,
  retentionPlan,
  rewriteManifest,
  snapshot,
  upsertCsv,
  withWindowsInstaller,
} from '../../../scripts/release-tools.mjs';

const BASE = 'https://github.com/miskibin/synkopa/releases/download/v0.9.41/';
const SHARED = ['Synkopa_0.9.41_x64-setup.exe', 'Synkopa_0.9.41_amd64.AppImage', 'Synkopa_0.9.41_amd64.deb', 'StinStudio-0.9.41-1.x86_64.rpm'];
const manifest = {
  version: '0.9.41',
  platforms: {
    'windows-x86_64': { signature: 's1', url: BASE + SHARED[0] },
    'windows-x86_64-nsis': { signature: 's1', url: BASE + SHARED[0] },
    'linux-x86_64': { signature: 's2', url: BASE + SHARED[1] },
    'linux-x86_64-deb': { signature: 's3', url: BASE + SHARED[2] },
    'linux-x86_64-rpm': { signature: 's4', url: BASE + SHARED[3] },
    'darwin-aarch64': { signature: 's5', url: BASE + 'Synkopa_aarch64.app.tar.gz' },
  },
};

const asset = (name: string, download_count = 0) => ({ name, download_count, state: 'uploaded' });
const release = (tag: string, names: string[], extra = {}) => ({
  id: Number(tag.replace(/\D/g, '')) || 1,
  tag_name: tag,
  draft: false,
  prerelease: false,
  published_at: '2026-12-01T00:00:00Z',
  assets: names.map(n => asset(n)),
  ...extra,
});

describe('updater manifest', () => {
  it('points every shared installer at its updater copy and keeps signatures', () => {
    const names = [...SHARED, ...SHARED.map(n => 'updater-' + n), 'Synkopa_aarch64.app.tar.gz', 'latest.json'];
    const out = rewriteManifest(manifest, names);
    expect(out.platforms['windows-x86_64'].url).toBe(BASE + 'updater-Synkopa_0.9.41_x64-setup.exe');
    expect(out.platforms['linux-x86_64-rpm'].url).toBe(BASE + 'updater-StinStudio-0.9.41-1.x86_64.rpm');
    expect(out.platforms['linux-x86_64'].signature).toBe('s2');
    // the macOS archive is updater-only already
    expect(out.platforms['darwin-aarch64'].url).toBe(BASE + 'Synkopa_aarch64.app.tar.gz');
    expect(out.version).toBe('0.9.41');
    // running it again changes nothing
    expect(rewriteManifest(out, names)).toEqual(out);
  });

  it('refuses to point at a copy that was not uploaded', () => {
    expect(() => rewriteManifest(manifest, SHARED)).toThrow(/updater-Synkopa_0.9.41_x64-setup.exe/);
  });
});

describe('download channels', () => {
  it('separates manual installers from updater downloads once a release has copies', () => {
    expect(channelOf('Synkopa_0.9.41_x64-setup.exe', { split: true })).toBe('manual');
    expect(channelOf('updater-Synkopa_0.9.41_x64-setup.exe', { split: true })).toBe('update');
    expect(channelOf('Synkopa_aarch64.app.tar.gz', { split: true })).toBe('update');
    expect(channelOf('Synkopa_0.9.41_aarch64.dmg', { split: true })).toBe('manual');
    expect(channelOf('latest.json', { split: true })).toBe('manifest');
    expect(channelOf('Synkopa_0.9.41_amd64.deb.sig', { split: true })).toBe('signature');
  });

  it('marks installers of older releases as shared, and model releases as resources', () => {
    expect(channelOf('Synkopa_0.9.38_amd64.AppImage', { split: false })).toBe('shared');
    expect(channelOf('Synkopa_0.9.38_aarch64.dmg', { split: false })).toBe('manual');
    expect(channelOf('htdemucs.onnx', { split: false, app: false })).toBe('resource');
  });
});

describe('statistics', () => {
  const repo = { stargazers_count: 185, forks_count: 14 };
  const day1 = snapshot('2026-12-01', repo, [
    { ...release('v0.9.41', []), assets: [asset('Synkopa_0.9.41_x64-setup.exe', 5), asset('updater-Synkopa_0.9.41_x64-setup.exe', 40), asset('latest.json', 300)] },
    { ...release('v0.9.9', []), assets: [asset('WAVE_0.9.9_x64-setup.exe', 12)] },
    { ...release('models-htdemucs-v1', []), prerelease: true, assets: [asset('htdemucs.onnx', 7)] },
  ]);

  it('totals each channel per platform', () => {
    expect(day1.totals.manual).toEqual({ total: 5, platforms: { windows: 5 } });
    expect(day1.totals.update).toEqual({ total: 40, platforms: { windows: 40 } });
    expect(day1.totals.shared.total).toBe(12);
    expect(day1.totals.manifest.total).toBe(300);
    expect(day1.totals.resource.total).toBe(7);
    expect(day1.repo).toEqual({ stars: 185, forks: 14 });
  });

  it('keeps the counts of a deleted release in the lifetime record', () => {
    const h1 = mergeHistory(null, day1);
    const day2 = snapshot('2026-12-02', repo, [
      // latest.json was re-uploaded: its counter restarted
      { ...release('v0.9.41', []), assets: [asset('Synkopa_0.9.41_x64-setup.exe', 9), asset('updater-Synkopa_0.9.41_x64-setup.exe', 41), asset('latest.json', 3)] },
    ]);
    const h2 = mergeHistory(h1, day2);
    expect(h2.releases['v0.9.9'].deleted_at).toBe('2026-12-02');
    expect(h2.releases['v0.9.9'].assets['WAVE_0.9.9_x64-setup.exe'].downloads).toBe(12);
    expect(h2.releases['v0.9.41'].assets['latest.json'].downloads).toBe(300);
    expect(h2.lifetime.shared.total).toBe(12);
    expect(h2.lifetime.manual.total).toBe(9);
    expect(h1.release_asset_downloads).toBe(364);
    expect(h2.release_asset_downloads).toBe(369);
    expect(mergeHistory(h2, snapshot('2026-12-03', repo, [])).release_asset_downloads).toBe(369);
    expect(h2.releases['v0.9.41'].first_seen).toBe('2026-12-01');
    // a deletion date is recorded once
    expect(mergeHistory(h2, { ...day2, date: '2026-12-03' }).releases['v0.9.9'].deleted_at).toBe('2026-12-02');
  });

  it('writes one set of rows per day, replacing a rerun of the same day', () => {
    const header = 'date,tag,channel,platform,downloads';
    const rows = downloadRows(day1);
    expect(rows).toContain('2026-12-01,v0.9.41,update,windows,40');
    const once = upsertCsv('', header, '2026-12-01', rows);
    expect(upsertCsv(once, header, '2026-12-01', rows)).toBe(once);
    expect(upsertCsv(once, header, '2026-12-02', ['2026-12-02,x']).split('\n')).toHaveLength(rows.length + 3);
  });
});

describe('release retention', () => {
  const tags = Array.from({ length: 15 }, (_, i) => `v0.9.${i + 1}`);
  const releases = [
    ...tags.map(t => release(t, [])),
    release('models-htdemucs-v1', ['htdemucs.onnx'], { prerelease: true }),
    release('v1.0.0-beta.1', [], { prerelease: true }),
    release('v0.9.99', [], { draft: true }),
  ];
  const latest = { platforms: { w: { url: 'https://github.com/miskibin/synkopa/releases/download/v0.9.15/x.exe' } } };

  it('keeps the newest ten, milestones and protected tags and never touches resources', () => {
    const plan = retentionPlan(releases, { keep_latest: 10, milestones: ['v0.9.2'], protect: ['^v0\\.9\\.1$'] }, { latestTag: 'v0.9.15', manifest: latest });
    expect(plan.remove.map(r => r.tag)).toEqual(['v0.9.5', 'v0.9.4', 'v0.9.3']);
    expect(plan.keep.find(k => k.tag === 'v0.9.2')?.reason).toBe('milestone');
    expect(plan.keep.find(k => k.tag === 'v0.9.1')?.reason).toBe('protected');
    const all = [...plan.keep.map(k => k.tag), ...plan.remove.map(r => r.tag)];
    expect(all).not.toContain('models-htdemucs-v1');
    expect(all).not.toContain('v1.0.0-beta.1');
    expect(all).not.toContain('v0.9.99');
  });

  it('keeps every release the current updater manifest downloads from', () => {
    const old = { platforms: { w: { url: 'https://github.com/miskibin/synkopa/releases/download/v0.9.3/x.exe' } } };
    const plan = retentionPlan(releases, { keep_latest: 10 }, { latestTag: 'v0.9.15', manifest: old });
    expect(plan.keep.find(k => k.tag === 'v0.9.3')?.reason).toBe('updater');
    expect(plan.remove.map(r => r.tag)).not.toContain('v0.9.3');
  });

  it('sorts by version, not by text', () => {
    const plan = retentionPlan([release('v0.9.9', []), release('v0.9.10', [])], { keep_latest: 1 }, { latestTag: 'v0.9.10', manifest: null });
    expect(plan.remove.map(r => r.tag)).toEqual(['v0.9.9']);
  });

  it('refuses to run without a safe picture of the updater', () => {
    expect(() => retentionPlan(releases, { keep_latest: 0 }, { latestTag: 'v0.9.15', manifest: latest })).toThrow();
    expect(() => retentionPlan(releases, { keep_latest: 10 }, { latestTag: '', manifest: latest })).toThrow();
    expect(() => retentionPlan(releases, { keep_latest: 10 }, { latestTag: 'v0.9.15', manifest: { platforms: {} } })).toThrow();
  });
});

describe('signed Windows installer in the manifest', () => {
  const installer = {
    version: '0.9.41',
    notes: 'notes',
    pubDate: '2026-12-01T00:00:00.000Z',
    url: BASE + 'Synkopa_0.9.41_x64-setup.exe',
    signature: 'signed',
  };

  it('starts the manifest when Windows publishes first', () => {
    const out = withWindowsInstaller(null, installer);
    expect(out.version).toBe('0.9.41');
    expect(out.pub_date).toBe(installer.pubDate);
    expect(Object.keys(out.platforms).sort()).toEqual(['windows-x86_64', 'windows-x86_64-nsis']);
    expect(out.platforms['windows-x86_64-nsis']).toEqual({ signature: 'signed', url: installer.url });
  });

  it('replaces the Windows entries and keeps the other platforms of the same version', () => {
    const out = withWindowsInstaller(manifest, installer);
    expect(out.platforms['windows-x86_64'].signature).toBe('signed');
    expect(out.platforms['linux-x86_64']).toEqual(manifest.platforms['linux-x86_64']);
    expect(out.platforms['darwin-aarch64']).toEqual(manifest.platforms['darwin-aarch64']);
  });

  it('drops platforms left over from another version', () => {
    const out = withWindowsInstaller({ ...manifest, version: '0.9.40' }, installer);
    expect(Object.keys(out.platforms).sort()).toEqual(['windows-x86_64', 'windows-x86_64-nsis']);
  });
});
