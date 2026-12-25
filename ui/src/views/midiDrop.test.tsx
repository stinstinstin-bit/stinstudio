// A .mid file dropped onto the Piano roll or a Channel Rack row goes into that channel (FL), not
// into a new pattern with a "StinStudio Piano" channel of its own; anywhere else it still does.
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

const fake = { pickMidiFile: vi.fn(async () => null) };
vi.mock('../api/backend', async orig => ({ ...(await orig<typeof import('../api/backend')>()), be: () => fake }));

const { osDragEnd, osDragOver, osDrop } = await import('./Browser');
const ui = await import('../state/ui');
const store = await import('../state/store');
const { emptyProject } = await import('../lib/factory');

const MID = 'C:\\Music\\Bass.mid';
let target: HTMLElement;

beforeEach(() => {
  const p = emptyProject();
  store.setS('project', p);
  ui.setU({ midiWin: null, pat: p.patterns[0].id, selCh: p.channels![0].id });
  document.body.innerHTML = `
    <div class="rollwin"><canvas id="roll"></canvas></div>
    <div class="rackwin"><div data-ch="${p.channels![1].id}"><span id="row"></span></div></div>
    <div id="elsewhere"></div>`;
  document.elementFromPoint = () => target;
});
afterEach(() => { osDragEnd(); document.body.innerHTML = ''; });

const at = (id: string) => { target = document.getElementById(id)!; };

describe('dropping a MIDI file', () => {
  it('onto the Piano roll imports into the channel it edits, in the current pattern', () => {
    at('roll');
    osDrop([MID], 10, 10, false);
    expect(ui.U.midiWin?.path).toBe(MID);
    expect(ui.U.midiWin?.into).toEqual({ pattern: store.S.project.patterns[0].id, ch: store.S.project.channels![0].id });
  });

  it('onto a Channel Rack row imports into that channel, and says so while it hovers', () => {
    at('row');
    expect(osDragOver(10, 10, [MID])).toBe(true);
    const name = store.S.project.channels![1].name;
    expect(ui.U.ghost?.name).toContain(name);
    // later moves name no files: the ones from the drag's start still count
    expect(osDragOver(12, 12)).toBe(true);
    osDrop([MID], 12, 12, false);
    expect(ui.U.midiWin?.into?.ch).toBe(store.S.project.channels![1].id);
  });

  it('anywhere else is not taken for a channel (the Playlist drop makes a new pattern, as before)', () => {
    at('elsewhere');
    expect(osDragOver(10, 10, [MID])).toBe(false);
    expect(ui.U.ghost).toBeNull();
  });
});
