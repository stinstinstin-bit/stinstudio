import { afterEach, describe, expect, it } from 'vitest';
import { setHoverTips } from './hoverTips';

const over = (el: Element) => el.dispatchEvent(new Event('pointerover', { bubbles: true }));
afterEach(() => { setHoverTips(true); document.body.innerHTML = ''; });

describe('hover help switch', () => {
  it('off: hides every tip under the pointer and gives it back when the pointer moves on', () => {
    document.body.innerHTML = '<div id="box" title="Box"><button id="a" title="Play">a</button></div><button id="b" title="Stop">b</button>';
    const [box, a, b] = ['box', 'a', 'b'].map(id => document.getElementById(id)!);
    setHoverTips(false);
    over(a);
    expect([box.title, a.title, b.title]).toEqual(['', '', 'Stop']);
    over(b);
    expect([box.title, a.title, b.title]).toEqual(['Box', 'Play', '']);
  });

  it('a tip that changes while it is hovered stays hidden, and the new one is given back', () => {
    document.body.innerHTML = '<button id="a" title="Old">a</button>';
    const a = document.getElementById('a')!;
    setHoverTips(false);
    over(a); a.title = 'New'; over(a);
    expect(a.title).toBe('');
    setHoverTips(true);
    expect(a.title).toBe('New');
  });

  it('covers a tip drawn inside a picture', () => {
    document.body.innerHTML = '<svg><g id="g"><title>Cable</title><path id="p"/></g></svg>';
    const text = document.querySelector('title')!;
    setHoverTips(false);
    over(document.getElementById('p')!);
    expect(text.textContent).toBe('');
    setHoverTips(true);
    expect(text.textContent).toBe('Cable');
  });

  it('on: touches nothing', () => {
    document.body.innerHTML = '<button id="a" title="Play">a</button>';
    over(document.getElementById('a')!);
    expect(document.getElementById('a')!.title).toBe('Play');
  });
});
