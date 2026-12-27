import { describe, expect, it, vi } from 'vitest';

describe('engineUrlFrom', () => {
  it('turns a site path into a WebSocket URL on the same host', async () => {
    vi.stubGlobal('location', { protocol: 'https:', host: 'demo.example', search: '' });
    const { engineUrlFrom } = await import('./webBackend');
    expect(engineUrlFrom('/engine')).toBe('wss://demo.example/engine');
    expect(engineUrlFrom('ws://127.0.0.1:8787')).toBe('ws://127.0.0.1:8787');
    expect(engineUrlFrom(undefined)).toBeNull();
    vi.unstubAllGlobals();
  });

  it('ignores ?engine= outside development builds', async () => {
    vi.stubGlobal('location', { protocol: 'https:', host: 'demo.example', search: '?engine=wss://elsewhere.example' });
    vi.stubEnv('DEV', false);
    vi.stubEnv('VITE_ENGINE_URL', '/engine');
    vi.resetModules();
    const { engineUrl } = await import('./webBackend');
    expect(engineUrl()).toBe('wss://demo.example/engine');
    vi.unstubAllEnvs();
    vi.unstubAllGlobals();
  });
});

describe('web download names', () => {
  it.each([
    ['Żółć - take 2.synkopa • — StinStudio', 'Żółć - take 2'],
    ['Lato — noc.ZIP — StinStudio', 'Lato — noc'],
    ['Song.synkopa — StinStudio', 'Song'],
    ['Song.stinstudio — StinStudio', 'Song'],
    ['ビート.v2 — StinStudio', 'ビート.v2'],
    ['...?.zip — StinStudio', 'Song'],
  ])('uses the project name from %s only once', async (title, stem) => {
    const { downloadStem } = await import('./webBackend');
    expect(downloadStem(title)).toBe(stem);
  });
});

it('queues burst requests in order, releases failed jobs and lets transport through', async () => {
  const { webJobs } = await import('./webBackend');
  const run = webJobs();
  let release!: () => void;
  const gate = new Promise<void>(resolve => { release = resolve; });
  const started: number[] = [];
  const jobs = Array.from({ length: 6 }, (_, i) => run('source_peaks', async () => {
    started.push(i);
    if (i === 0) throw new Error('missing source');
    if (i < 4) await gate;
    return i;
  }));
  expect(started).toEqual([0, 1, 2, 3]);
  const play = vi.fn(async () => true);
  void run('transport_play', play);
  void run('transport_stop', play);
  expect(play).toHaveBeenCalledTimes(2);
  await expect(jobs[0]).rejects.toThrow('missing source');
  await expect(Promise.all(jobs.slice(4))).resolves.toEqual([4, 5]);
  expect(started).toEqual([0, 1, 2, 3, 4, 5]);
  release();
  await Promise.all(jobs.slice(1));
});
