// The actual rendered walkthrough, not a mock navigation model.
import { fireEvent, render, screen } from '@solidjs/testing-library';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { filterTour, TOUR_CHAPTERS, TOUR_GROUPS } from '../lib/featureTour';
import { createSignal } from '../lib/reactive';
import { settle, nextTask } from '../test/settle';
import { closeFeatureTour, FeatureTour, FeatureTourButton, resetFeatureTour } from './FeatureTour';

const breathe = async () => { await nextTask(); settle(); };
const chapter = (id: string) => document.querySelector<HTMLButtonElement>(`[data-tour-id="${id}"]`)!;
const open = () => { fireEvent.click(screen.getByRole('button', { name: 'Feature walkthrough' })); settle(); };
const box = () => document.querySelector<HTMLElement>('[data-feature-tour]');

describe('optional feature walkthrough', () => {
  const launch = vi.fn();
  let canLaunch: () => boolean;
  let setCanLaunch: (value: boolean) => boolean;
  beforeEach(() => {
    closeFeatureTour();
    resetFeatureTour();
    launch.mockClear();
    [canLaunch, setCanLaunch] = createSignal(true);
    render(() => <><FeatureTourButton/><FeatureTour canLaunch={canLaunch} launch={launch}/></>);
  });
  afterEach(() => { closeFeatureTour(); resetFeatureTour(); settle(); });

  it('starts closed; opening shows all major categories without taking any action', () => {
    expect(box()).toBeNull();
    open();
    expect(box()).not.toBeNull();
    expect(screen.getByRole('dialog', { name: 'Feature walkthrough' })).toBeTruthy();
    expect(box()!.querySelectorAll('[data-tour-id]')).toHaveLength(TOUR_CHAPTERS.length);
    expect(TOUR_CHAPTERS.length).toBeGreaterThanOrEqual(18);
    for (const group of TOUR_GROUPS) expect(box()!.textContent).toContain(group);
    expect(launch).not.toHaveBeenCalled();
  });

  it('finds feature-specific tool names and instructions; clear restores the complete list', () => {
    open();
    const search = screen.getByRole('searchbox', { name: 'Find any feature' });
    fireEvent.input(search, { target: { value: 'autotune' } }); settle();
    expect(chapter('vocal')).toBeTruthy();
    expect(box()!.querySelectorAll('[data-tour-id]').length).toBeLessThan(TOUR_CHAPTERS.length);
    fireEvent.input(search, { target: { value: 'nonexistent zzzz' } }); settle();
    expect(screen.getByRole('heading', { name: 'No matching features' })).toBeTruthy();
    fireEvent.click(screen.getByRole('button', { name: 'Clear search' })); settle();
    expect(box()!.querySelectorAll('[data-tour-id]')).toHaveLength(TOUR_CHAPTERS.length);
  });

  it('supports skip, previous, explicit review, resume and replay without marking skipped chapters reviewed', () => {
    open();
    fireEvent.click(screen.getByRole('button', { name: 'Skip / next' })); settle();
    expect(chapter('audio-device').getAttribute('aria-current')).toBe('step');
    expect(box()!.textContent).toContain('0 / ' + TOUR_CHAPTERS.length);
    fireEvent.click(screen.getByRole('button', { name: 'Mark reviewed' })); settle();
    expect(chapter('sounds').getAttribute('aria-current')).toBe('step');
    expect(chapter('audio-device').textContent).toContain('Reviewed');
    fireEvent.click(screen.getByRole('button', { name: 'Previous' })); settle();
    expect(chapter('audio-device').getAttribute('aria-current')).toBe('step');
    fireEvent.click(screen.getByRole('button', { name: 'Back to studio' })); settle();
    expect(box()).toBeNull();
    open();
    expect(chapter('audio-device').getAttribute('aria-current')).toBe('step');
    fireEvent.click(screen.getByRole('button', { name: 'Replay from start' })); settle();
    expect(chapter('projects').getAttribute('aria-current')).toBe('step');
    expect(box()!.textContent).toContain('0 / ' + TOUR_CHAPTERS.length);
    expect(launch).not.toHaveBeenCalled();
  });

  it('shows advanced details and hands off only an explicitly opened real view; resumes at that chapter', () => {
    open();
    fireEvent.click(chapter('vocal')); settle();
    expect(box()!.querySelector('details summary')?.textContent).toBe('Advanced controls');
    const details = box()!.querySelector('details')!;
    expect(details.open).toBe(false);
    expect(details.textContent).toContain('does not send your voice');
    fireEvent.click(screen.getByRole('button', { name: 'Open Vocal window' })); settle();
    expect(launch).toHaveBeenCalledExactlyOnceWith('vocal');
    expect(box()).toBeNull();
    open();
    expect(chapter('vocal').getAttribute('aria-current')).toBe('step');
    expect(box()!.textContent).toContain('0 / ' + TOUR_CHAPTERS.length);
  });

  it('keeps the active guided start intact when real-view launch is unavailable', () => {
    setCanLaunch(false);
    open();
    fireEvent.click(chapter('vocal')); settle();
    expect(screen.queryByRole('button', { name: 'Open Vocal window' })).toBeNull();
    expect(box()!.textContent).toContain('Open the full studio first');
    expect(launch).not.toHaveBeenCalled();
  });

  it('supports Escape and focuses the search when opened', async () => {
    open();
    await breathe();
    const search = screen.getByRole('searchbox', { name: 'Find any feature' });
    expect(document.activeElement).toBe(search);
    fireEvent.keyDown(search, { key: 'Escape' }); settle();
    expect(box()).toBeNull();
    expect(launch).not.toHaveBeenCalled();
  });

  it('has unique IDs, complete chapter steps and broad matching without false marketing claims', () => {
    expect(new Set(TOUR_CHAPTERS.map(c => c.id)).size).toBe(TOUR_CHAPTERS.length);
    for (const c of TOUR_CHAPTERS) {
      expect(c.steps.length).toBeGreaterThanOrEqual(3);
      expect(c.advanced.length).toBeGreaterThanOrEqual(2);
      expect(c.destinationLabel).toBeTruthy();
    }
    for (const term of ['ad-lib','MIDI learn','stems','drum','plugin','delay','automation','preset exchange','warp','mastering','FLAC','push to talk'])
      expect(filterTour(term).length).toBeGreaterThan(0);
    expect(filterTour('notarealfeature123')).toHaveLength(0);
  });
});
