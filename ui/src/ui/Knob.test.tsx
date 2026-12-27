// Knob, MiniKnob, Segmented and NumField: the continuous controls of every effect and channel window.
import { fireEvent, render, screen } from '@solidjs/testing-library';
import { createSignal } from '../lib/reactive';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { settle } from '../test/settle';
import { resetDblCheck, resetKnobClick } from './drag';
import { Knob, MiniKnob, NumField, parseNum, Segmented } from './Knob';

beforeEach(() => { resetDblCheck(); resetKnobClick(); });

function knob(extra: Partial<Parameters<typeof Knob>[0]> = {}) {
  const [v, setV] = createSignal(0.5);
  const h = { onStart: vi.fn(), onChange: vi.fn((t: number) => setV(t)), onEnd: vi.fn(), onReset: vi.fn(), onWheel: vi.fn(), onMenu: vi.fn() };
  const r = render(() => <Knob t={v} text={() => Math.round(v() * 100) + '%'} label="Mix" key="mix" {...h} {...extra} />);
  const dial = r.container.querySelector('.dial') as HTMLElement;
  return { ...h, dial, v, r };
}

describe('Knob', () => {
  it('shows its label and value text, and follows the value', () => {
    const k = knob();
    expect(screen.getByText('Mix')).toBeTruthy();
    expect(screen.getByText('50%')).toBeTruthy();
    fireEvent.pointerDown(k.dial, { button: 0, clientY: 100 });
    fireEvent.pointerMove(window, { clientY: 85 });
    settle();
    expect(screen.getByText('60%')).toBeTruthy();
    fireEvent.pointerUp(window, {});
  });

  it('drags up to raise: start, changes, end; 150 px is the whole travel', () => {
    const k = knob();
    fireEvent.pointerDown(k.dial, { button: 0, clientY: 200 });
    expect(k.onStart).toHaveBeenCalledOnce();
    fireEvent.pointerMove(window, { clientY: 170 });
    expect(k.onChange).toHaveBeenLastCalledWith(expect.closeTo(0.7, 6));
    fireEvent.pointerMove(window, { clientY: 0 }); // far past the top: clamped
    expect(k.onChange).toHaveBeenLastCalledWith(1);
    fireEvent.pointerUp(window, {});
    expect(k.onEnd).toHaveBeenCalledOnce();
  });

  it('Ctrl or Shift drags fine (a fifth of the speed)', () => {
    const k = knob();
    fireEvent.pointerDown(k.dial, { button: 0, clientY: 200 });
    fireEvent.pointerMove(window, { clientY: 170, ctrlKey: true });
    expect(k.onChange).toHaveBeenLastCalledWith(expect.closeTo(0.54, 6));
    fireEvent.pointerUp(window, {});
  });

  it('only vertical travel turns it (FL): sideways movement is ignored, every pixel up counts', () => {
    const k = knob();
    fireEvent.pointerDown(k.dial, { button: 0, clientX: 100, clientY: 100 });
    fireEvent.pointerMove(window, { clientX: 160, clientY: 100 });
    expect(k.onChange).not.toHaveBeenCalled();
    fireEvent.pointerMove(window, { clientX: 160, clientY: 99 });
    expect(k.onChange).toHaveBeenLastCalledWith(expect.closeTo(0.5 + 1 / 150, 6));
    fireEvent.pointerMove(window, { clientX: 90, clientY: 129, shiftKey: true });
    expect(k.onChange).toHaveBeenLastCalledWith(expect.closeTo(0.5 + 1 / 150 - 0.04, 6));
    fireEvent.pointerUp(window, {});
  });

  it('hides the pointer and holds it in place while dragging (pointer lock), and lets it go on release', () => {
    const k = knob();
    let lockEl: Element | null = null;
    Object.defineProperty(document, 'pointerLockElement', { configurable: true, get: () => lockEl });
    const exit = vi.fn(() => { lockEl = null; document.dispatchEvent(new Event('pointerlockchange')); });
    Object.defineProperty(document, 'exitPointerLock', { configurable: true, value: exit });
    const request = vi.fn(function (this: Element) { lockEl = this; document.dispatchEvent(new Event('pointerlockchange')); return Promise.resolve(); });
    Object.defineProperty(k.dial, 'requestPointerLock', { configurable: true, value: request });
    try {
      fireEvent.pointerDown(k.dial, { button: 0, clientY: 300 });
      expect(request).toHaveBeenCalledOnce();
      // the move that enters the lock carries the cursor warp (WebView2): ignored
      fireEvent.pointerMove(window, { clientY: 300, movementY: 400 });
      expect(k.onChange).not.toHaveBeenCalled();
      // a glitch spike mid-drag is ignored too
      fireEvent.pointerMove(window, { clientY: 300, movementY: -300 });
      expect(k.onChange).not.toHaveBeenCalled();
      fireEvent.pointerMove(window, { clientY: 300, movementY: -3 });
      expect(k.onChange).toHaveBeenLastCalledWith(expect.closeTo(0.5 + 3 / 150, 6));
      // locked: clientY stands still, the movement is what counts (no screen edge to run into)
      for (let i = 0; i < 3; i++) fireEvent.pointerMove(window, { clientY: 300, movementY: -50 });
      expect(k.onChange).toHaveBeenLastCalledWith(1);
      fireEvent.pointerMove(window, { clientY: 300, movementY: 30 });
      expect(k.onChange).toHaveBeenLastCalledWith(expect.closeTo(0.8, 6));
      fireEvent.pointerUp(window, {});
      expect(exit).toHaveBeenCalledOnce();
      expect(k.onEnd).toHaveBeenCalledOnce();
    } finally {
      delete (document as { pointerLockElement?: unknown }).pointerLockElement;
      delete (document as { exitPointerLock?: unknown }).exitPointerLock;
    }
  });

  it('a lock granted only after a quick click is let go at once', async () => {
    const k = knob();
    let lockEl: Element | null = null, grant: () => void = () => {};
    Object.defineProperty(document, 'pointerLockElement', { configurable: true, get: () => lockEl });
    const exit = vi.fn(() => { lockEl = null; document.dispatchEvent(new Event('pointerlockchange')); });
    Object.defineProperty(document, 'exitPointerLock', { configurable: true, value: exit });
    Object.defineProperty(k.dial, 'requestPointerLock', { configurable: true, value: function (this: Element) {
      return new Promise<void>(res => { grant = () => { lockEl = this; document.dispatchEvent(new Event('pointerlockchange')); res(); }; });
    } });
    try {
      fireEvent.pointerDown(k.dial, { button: 0, clientY: 100 });
      fireEvent.pointerUp(window, {});
      grant();
      await Promise.resolve();
      expect(exit).toHaveBeenCalled();
      expect(lockEl).toBeNull();
    } finally {
      delete (document as { pointerLockElement?: unknown }).pointerLockElement;
      delete (document as { exitPointerLock?: unknown }).exitPointerLock;
    }
  });

  it('stops listening when the drag ends, and releases the drag cursor', () => {
    const k = knob();
    fireEvent.pointerDown(k.dial, { button: 0, clientY: 200 });
    expect(document.documentElement.classList.contains('dragcur')).toBe(true);
    fireEvent.pointerUp(window, {});
    expect(document.documentElement.classList.contains('dragcur')).toBe(false);
    fireEvent.pointerMove(window, { clientY: 100 });
    expect(k.onChange).not.toHaveBeenCalled();
  });

  it('a cancelled pointer ends the drag too', () => {
    const k = knob();
    fireEvent.pointerDown(k.dial, { button: 0, clientY: 200 });
    fireEvent.pointerCancel(window, {});
    expect(k.onEnd).toHaveBeenCalledOnce();
    fireEvent.pointerMove(window, { clientY: 100 });
    expect(k.onChange).not.toHaveBeenCalled();
  });

  it('Alt+click, a middle click or a double click resets to the default', () => {
    const k = knob();
    fireEvent.pointerDown(k.dial, { button: 0, altKey: true, clientX: 5, clientY: 5 });
    expect(k.onReset).toHaveBeenCalledOnce();
    expect(k.onStart).not.toHaveBeenCalled();
    fireEvent.pointerDown(k.dial, { button: 1, clientX: 5, clientY: 5 });
    expect(k.onReset).toHaveBeenCalledTimes(2);
    fireEvent.pointerDown(k.dial, { button: 0, clientX: 5, clientY: 5 });
    fireEvent.pointerUp(window, {});
    fireEvent.pointerDown(k.dial, { button: 0, clientX: 5, clientY: 5 });
    expect(k.onReset).toHaveBeenCalledTimes(3);
    // the second press resets instead of starting a drag
    expect(k.onStart).toHaveBeenCalledOnce();
    fireEvent.pointerMove(window, { clientY: -100 });
    expect(k.onChange).not.toHaveBeenCalled();
  });

  it('two quick nudges, a sideways drag and a press, or two clicks far apart are not a double click', () => {
    const k = knob();
    // a nudge: press, turn, release, then press again at once
    fireEvent.pointerDown(k.dial, { button: 0, clientY: 100 });
    fireEvent.pointerMove(window, { clientY: 90 });
    fireEvent.pointerUp(window, {});
    fireEvent.pointerDown(k.dial, { button: 0, clientY: 100 });
    fireEvent.pointerUp(window, {});
    expect(k.onReset).not.toHaveBeenCalled();
    expect(k.onStart).toHaveBeenCalledTimes(2);
    // a sideways drag leaves the value alone but is no click either
    resetKnobClick();
    fireEvent.pointerDown(k.dial, { button: 0, clientX: 100, clientY: 100 });
    fireEvent.pointerMove(window, { clientX: 140, clientY: 100 });
    fireEvent.pointerUp(window, {});
    fireEvent.pointerDown(k.dial, { button: 0, clientX: 100, clientY: 100 });
    fireEvent.pointerUp(window, {});
    expect(k.onReset).not.toHaveBeenCalled();
    // a click, then a second one after the double-click window
    resetKnobClick();
    const now = vi.spyOn(performance, 'now');
    now.mockReturnValue(1000);
    fireEvent.pointerDown(k.dial, { button: 0, clientY: 100 });
    fireEvent.pointerUp(window, {});
    now.mockReturnValue(1500);
    fireEvent.pointerDown(k.dial, { button: 0, clientY: 100 });
    fireEvent.pointerUp(window, {});
    now.mockRestore();
    expect(k.onReset).not.toHaveBeenCalled();
  });

  it('a click on one knob and then on another is not a double click', () => {
    const a = knob(), b = knob({ key: 'other' });
    fireEvent.pointerDown(a.dial, { button: 0 });
    fireEvent.pointerUp(window, {});
    fireEvent.pointerDown(b.dial, { button: 0 });
    fireEvent.pointerUp(window, {});
    expect(a.onReset).not.toHaveBeenCalled();
    expect(b.onReset).not.toHaveBeenCalled();
  });

  it('right-click opens its menu at the pointer and does not drag', () => {
    const k = knob();
    fireEvent.pointerDown(k.dial, { button: 2, clientX: 40, clientY: 60 });
    expect(k.onMenu).toHaveBeenCalledWith(40, 60);
    expect(k.onStart).not.toHaveBeenCalled();
  });

  it('the wheel steps 2 % (Shift: 0.4 %) and ignores a zero delta', () => {
    const k = knob();
    fireEvent.wheel(k.dial, { deltaY: -100 });
    expect(k.onWheel).toHaveBeenLastCalledWith(expect.closeTo(0.52, 6));
    fireEvent.wheel(k.dial, { deltaY: 100, shiftKey: true });
    expect(k.onWheel).toHaveBeenLastCalledWith(expect.closeTo(0.496, 6));
    fireEvent.wheel(k.dial, { deltaY: 0 });
    expect(k.onWheel).toHaveBeenCalledTimes(2);
  });

  it('marks an automated parameter', () => {
    const [auto, setAuto] = createSignal(false);
    const k = knob({ automated: auto });
    const root = k.dial.parentElement!;
    expect(root.classList.contains('auto')).toBe(false);
    setAuto(true);
    settle();
    expect(root.classList.contains('auto')).toBe(true);
    expect(root.querySelector('.autodot')).not.toBeNull();
  });

  it('a header knob (size="hd") drags and wheels from its label and value too', () => {
    const k = knob({ size: 'hd' });
    const root = k.dial.parentElement!;
    const lab = root.querySelector('.lab') as HTMLElement;
    const val = root.querySelector('.val') as HTMLElement;
    expect(k.dial.style.width).toBe('30px');
    fireEvent.pointerDown(val, { button: 0, clientY: 200 });
    fireEvent.pointerMove(window, { clientY: 170 });
    fireEvent.pointerUp(window, {});
    expect(k.onStart).toHaveBeenCalledTimes(1);
    expect(k.onChange).toHaveBeenLastCalledWith(expect.closeTo(0.7, 6));
    fireEvent.wheel(lab, { deltaY: -100 });
    expect(k.onWheel).toHaveBeenLastCalledWith(expect.closeTo(0.72, 6));
  });
});

describe('MiniKnob', () => {
  it('drags (150 px travel, as Knob), resets on Alt, opens its menu on right-click, never lets a click through', () => {
    const [v, setV] = createSignal(0);
    const h = { onStart: vi.fn(), onChange: vi.fn((t: number) => setV(t)), onEnd: vi.fn(), onReset: vi.fn(), onWheel: vi.fn(), onMenu: vi.fn() };
    const outer = vi.fn();
    render(() => <div onClick={outer}><MiniKnob t={v} key="k" title="Send level" {...h} /></div>);
    const el = screen.getByTitle('Send level');
    fireEvent.pointerDown(el, { button: 0, clientY: 100 });
    fireEvent.pointerMove(window, { clientY: 25 });
    fireEvent.pointerUp(window, {});
    expect(h.onChange).toHaveBeenLastCalledWith(0.5);
    expect(h.onEnd).toHaveBeenCalledOnce();
    fireEvent.pointerDown(el, { button: 0, altKey: true });
    expect(h.onReset).toHaveBeenCalledOnce();
    fireEvent.pointerDown(el, { button: 2, clientX: 3, clientY: 4 });
    expect(h.onMenu).toHaveBeenCalledWith(3, 4);
    fireEvent.click(el);
    expect(outer).not.toHaveBeenCalled();
  });
});

describe('Segmented', () => {
  it('lights the current option and picks another on click', () => {
    const [v, setV] = createSignal(1);
    const pick = vi.fn((i: number) => setV(i));
    render(() => <Segmented options={['Off', 'Soft', 'Hard']} value={v} pick={pick} />);
    expect(screen.getByRole('button', { name: 'Soft' }).classList.contains('on')).toBe(true);
    fireEvent.click(screen.getByRole('button', { name: 'Hard' }));
    settle();
    expect(pick).toHaveBeenCalledWith(2);
    expect(screen.getByRole('button', { name: 'Hard' }).classList.contains('on')).toBe(true);
    expect(screen.getByRole('button', { name: 'Soft' }).classList.contains('on')).toBe(false);
  });
});

describe('NumField', () => {
  function field(disabled = false) {
    const [v, setV] = createSignal(440);
    const apply = vi.fn((x: number, _mode: string) => { setV(x); });
    const r = render(() => (
      <NumField label="Freq" value={v} text={x => x + ' Hz'} drag={(v0, d) => v0 + d} parse={parseNum} apply={apply} disabled={() => disabled} />
    ));
    return { apply, el: r.container.querySelector('.numf') as HTMLElement };
  }

  it('drags only after 2 px, then begins, moves and ends', () => {
    const { apply, el } = field();
    fireEvent.pointerDown(el, { button: 0, clientX: 0, clientY: 100 });
    fireEvent.pointerMove(window, { clientX: 1, clientY: 100 });
    expect(apply).not.toHaveBeenCalled();
    fireEvent.pointerMove(window, { clientX: 0, clientY: 90 });
    expect(apply.mock.calls.map(c => c[1])).toEqual(['begin', 'move']);
    expect(apply).toHaveBeenLastCalledWith(450, 'move');
    fireEvent.pointerUp(window, {});
    expect(apply).toHaveBeenLastCalledWith(450, 'end');
  });

  it('a press without a drag is no edit', () => {
    const { apply, el } = field();
    fireEvent.pointerDown(el, { button: 0, clientX: 0, clientY: 0 });
    fireEvent.pointerUp(window, {});
    expect(apply).not.toHaveBeenCalled();
  });

  it('double-click to type: Enter sets the parsed value, Escape keeps the old one', async () => {
    const { apply, el } = field();
    const dbl = () => { fireEvent.pointerDown(el, { button: 0 }); fireEvent.pointerUp(window, {}); fireEvent.pointerDown(el, { button: 0 }); };
    dbl();
    const input = await screen.findByRole('textbox');
    (input as HTMLInputElement).value = '1.2k';
    fireEvent.keyDown(input, { key: 'Enter' });
    expect(apply).toHaveBeenLastCalledWith(1200, 'set');
    expect(screen.queryByRole('textbox')).toBeNull();
    resetDblCheck();
    dbl();
    const again = await screen.findByRole('textbox');
    (again as HTMLInputElement).value = '9';
    fireEvent.keyDown(again, { key: 'Escape' });
    expect(apply).toHaveBeenCalledTimes(1);
    expect(screen.getByText('1200 Hz')).toBeTruthy();
  });

  it('keyboard: Enter or Space on the focused field opens the typed edit', async () => {
    const { apply, el } = field();
    el.focus();
    fireEvent.keyDown(el, { key: 'Enter' });
    const input = screen.getByRole('textbox') as HTMLInputElement;
    await new Promise(r => setTimeout(r, 5)); // begin()'s focus is delayed: let the input TAKE it
    expect(document.activeElement).toBe(input); // so the completion keys land in a focused input
    input.value = '9';
    fireEvent.keyDown(input, { key: 'Enter' });
    expect(apply).toHaveBeenLastCalledWith(9, 'set');
    expect(document.activeElement).toBe(el); // the field takes the focus back, not <body>
    el.focus();
    fireEvent.keyDown(el, { key: ' ' });
    const again = screen.getByRole('textbox') as HTMLInputElement;
    await new Promise(r => setTimeout(r, 5));
    expect(document.activeElement).toBe(again);
    again.value = '3';
    fireEvent.keyDown(again, { key: 'Escape' });
    expect(apply).toHaveBeenCalledTimes(1); // the Escape cancelled
    expect(document.activeElement).toBe(el); // a cancelled edit leaves the field focused too
  });

  it('disabled: shows a dash and ignores drags and the wheel', () => {
    const { apply, el } = field(true);
    expect(el.textContent).toContain('—');
    fireEvent.pointerDown(el, { button: 0, clientY: 100 });
    fireEvent.pointerMove(window, { clientY: 0 });
    fireEvent.pointerUp(window, {});
    fireEvent.wheel(el, { deltaY: -100 });
    expect(apply).not.toHaveBeenCalled();
  });

  it('parseNum reads k suffixes, commas and units', () => {
    expect(parseNum('1.2k')).toBe(1200);
    expect(parseNum('-3,5 dB')).toBe(-3.5);
    expect(parseNum('abc')).toBeNull();
  });
});
