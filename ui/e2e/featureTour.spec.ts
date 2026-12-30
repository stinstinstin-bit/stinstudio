// Real browser journey: explicit welcome entry, optional/replayable tour, menu entry and actual
// Browser/Session navigation. The mock engine makes this safe: no hardware input or user songs.
import { test as base } from '@playwright/test';
import { engine, expect, pickLight, test } from './fixtures';

base('optional walkthrough from Guided start keeps the welcome and its project intact', async ({ page }) => {
  await page.goto('/');
  await pickLight(page);
  const welcome = page.getByRole('dialog', { name: 'Make your first beat' });
  const tour = page.getByRole('dialog', { name: 'Feature walkthrough' });
  await expect(tour).toBeHidden();
  const before = await engine(page);
  await welcome.getByRole('button', { name: 'Feature walkthrough' }).click();
  await expect(tour).toBeVisible();
  await expect(tour.getByRole('searchbox', { name: 'Find any feature' })).toBeFocused();
  await tour.getByRole('searchbox').fill('vocal');
  await tour.locator('[data-tour-id="vocal"]').click();
  await expect(tour.getByRole('heading', { name: 'Vocal presets, tuning & engineer' })).toBeVisible();
  await tour.getByText('Advanced controls', { exact: true }).click();
  await expect(tour.getByText(/does not send your voice/)).toBeVisible();
  await expect(tour.getByRole('button', { name: 'Open Vocal window' })).toHaveCount(0);
  await page.keyboard.press('Escape');
  await expect(tour).toBeHidden();
  await expect(welcome).toBeVisible();
  expect((await engine(page)).project).toEqual(before.project);
});

test('Help walkthrough searches, reviews, resumes and opens a real studio view without changing the song', async ({ app }) => {
  const tour = app.getByRole('dialog', { name: 'Feature walkthrough' });
  const before = await engine(app);
  const open = async () => {
    await app.getByRole('menuitem', { name: 'Help', exact: true }).click();
    await app.getByRole('menuitem', { name: 'Feature walkthrough', exact: true }).click();
    await expect(tour).toBeVisible();
  };
  await open();
  await expect(tour.locator('[data-tour-id]')).toHaveCount(19);
  await tour.getByRole('button', { name: 'Skip / next' }).click();
  await expect(tour.getByRole('heading', { name: 'Connect audio & microphone' })).toBeVisible();
  await expect(tour.getByText('0 / 19 chapters reviewed')).toBeVisible();
  await tour.getByRole('button', { name: 'Mark reviewed' }).click();
  await expect(tour.getByText('1 / 19 chapters reviewed')).toBeVisible();
  await tour.getByRole('searchbox').fill('session');
  await tour.locator('[data-tour-id="performance"]').click();
  await tour.getByRole('button', { name: 'Show Session view' }).click();
  await expect(tour).toBeHidden();
  await expect(app.locator('.sesview')).toBeVisible();
  await open();
  await expect(tour.getByRole('heading', { name: 'Session, live performance & MIDI' })).toBeVisible();
  await tour.getByRole('button', { name: 'Replay from start' }).click();
  await expect(tour.getByText('0 / 19 chapters reviewed')).toBeVisible();
  await expect(tour.getByRole('heading', { name: 'Projects & your workspace' })).toBeVisible();
  await tour.getByRole('button', { name: 'Back to studio' }).click();
  expect((await engine(app)).project).toEqual(before.project);
  expect((await engine(app)).transport.rec).toBe(before.transport.rec);
});
