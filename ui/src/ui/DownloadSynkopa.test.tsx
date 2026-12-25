// @vitest-environment jsdom
import { render } from '@solidjs/testing-library';
import { expect, it } from 'vitest';
import { createSignal } from '../lib/reactive';
import { settle } from '../test/settle';
import { DemoMessage } from './DownloadSynkopa';

it('links only the download phrase and preserves the surrounding error as text', () => {
  const full = 'Demo full; Download StinStudio. <b>Try later or download StinStudio.</b>';
  const [message, setMessage] = createSignal(full);
  const { container } = render(() => <DemoMessage text={message()} />);
  expect(container.textContent).toBe(full);
  expect(container.querySelector('b')).toBeNull();
  const links = [...container.querySelectorAll('a')];
  expect(links.map(a => a.textContent)).toEqual(['Download StinStudio', 'download StinStudio']);
  for (const a of links) {
    expect(a.href).toBe('https://github.com/stinstinstin-bit/stinstudio/releases/latest');
    expect(a.target).toBe('_blank');
    expect(a.rel).toBe('noopener');
  }
  setMessage('Something else went wrong.');
  settle();
  expect(container.textContent).toBe('Something else went wrong.');
  expect(container.querySelector('a')).toBeNull();
});
