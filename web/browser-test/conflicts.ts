import { randomUUID } from 'node:crypto';
import { rm } from 'node:fs/promises';

import { expect, type BrowserContext, type Page, type PlaywrightWorkerArgs, type TestInfo, type TestType } from '@playwright/test';

import { expectProgramFiles } from './remember-me.ts';

interface Support {
  test: TestType<any, any>;
  widths: { width: number; height: number }[];
  addPasskey(page: Page): Promise<void>;
  signIn(page: Page, address: string): Promise<void>;
  pressSignIn(page: Page): Promise<void>;
  askAsPhone(page: Page, method: string, path: string, body?: object): Promise<any>;
  expectUsable(page: Page): Promise<void>;
  openProfile(
    playwright: PlaywrightWorkerArgs['playwright'],
    testInfo: TestInfo,
    usedProfile?: string,
  ): Promise<{ context: BrowserContext; profile: string; problems: string[] }>;
}

interface Revision {
  id: string;
  itemId: string;
}

const DIFFERENT = 'Changed differently on two devices';

/** The decisions on Conflicts. The phone plays both other devices: it changes the same Revision twice. */
export function testConflicts(support: Support): void {
  const { test, signIn, askAsPhone, expectUsable } = support;

  const detail = (page: Page) => page.locator('app-checklist-detail');
  const openEntries = (page: Page) => detail(page).locator('ul.open li');
  const synced = (page: Page) => detail(page).getByRole('img', { name: 'Synced', exact: true });
  const dialog = (page: Page) => page.getByRole('dialog');
  const apply = (page: Page) => dialog(page).getByRole('button', { name: 'Apply' });
  const listRow = (page: Page, title: string) => page.locator('app-checklist-list li').filter({ hasText: title });

  /** One Revision of a Checklist with the entries `entry-0`, `entry-1`, ...; `undefined` as text leaves one out. */
  async function push(
    page: Page,
    title: string,
    texts: (string | undefined)[],
    { base, ...changes }: { base?: Revision; parent_id?: null; encoding?: string; deleted?: boolean } = {},
  ): Promise<Revision> {
    const revision = { id: randomUUID(), itemId: base?.itemId ?? randomUUID() };
    const entries = texts.flatMap((text, index) => {
      if (text === undefined) return [];
      const [checked, position] = [false, index + 1].map((value) => ({ value, changed_at: 1 }));
      return [{ id: `entry-${index}`, text, checked, position }];
    });
    const { results } = await askAsPhone(page, 'POST', '/sync/push', {
      revisions: [
        {
          id: revision.id,
          item_id: revision.itemId,
          module: 'checklists',
          item_type: 'checklist',
          encoding: 'json',
          content: JSON.stringify({ title, entries }),
          deleted: false,
          parent_id: base?.id ?? null,
          ...changes,
        },
      ],
    });
    expect(results[0].rejection).toBeNull();
    return revision;
  }

  /** What every other device gets. */
  async function onPhone(page: Page, { itemId }: Revision) {
    const { items, has_more } = await askAsPhone(page, 'GET', '/sync/changes?since=0');
    expect(has_more).toBe(false);
    const { revision, conflicts } = items.find(({ id }: { id: string }) => id === itemId);
    const { title, entries } = JSON.parse(revision.content);
    const texts = entries
      .toSorted((one: any, other: any) => one.position.value - other.position.value)
      .map(({ text }: { text: string }) => text);
    return { title, texts, deleted: revision.deleted, conflicts: conflicts.length };
  }

  const fetchChanges = (page: Page) => page.evaluate(() => void document.dispatchEvent(new Event('visibilitychange')));

  async function choose(page: Page, choice: string): Promise<void> {
    await dialog(page).getByRole('radio', { name: choice, exact: true }).check();
    await apply(page).click();
    await expect(dialog(page)).toHaveCount(0);
  }

  test.describe('Conflicts', () => {
    test('two texts: with the keyboard, and not over a version that arrives meanwhile', async ({ page }) => {
      const base = await push(page, 'Orchard', ['Apples', 'Pears']);
      await push(page, 'Orchard', ['Red apples', 'Pears'], { base });
      await push(page, 'Orchard', ['Green apples', 'Pears'], { base });
      await signIn(page, 'checklists');
      await expect(listRow(page, 'Orchard').getByRole('img', { name: DIFFERENT })).toBeVisible();
      await listRow(page, 'Orchard').getByRole('img').click(); // the whole row opens the Checklist
      const marker = page.getByRole('button', { name: 'Red apples: changed differently on two devices, decide' });
      await expect(marker).toBeVisible();
      await expect(page.getByRole('button', { name: 'Edit Red apples' })).toHaveCount(0);
      await expect(dialog(page)).toHaveCount(0);
      await expect(detail(page).getByText(DIFFERENT)).toHaveCount(0);

      // The rest stays usable.
      await page.getByLabel('New entry').fill('Plums');
      await page.keyboard.press('Enter');
      await page.getByRole('checkbox', { name: 'Red apples' }).check();
      await expect(synced(page)).toBeVisible();
      expect(await onPhone(page, base)).toMatchObject({ texts: ['Red apples', 'Pears', 'Plums'], conflicts: 1 });

      await marker.focus();
      await page.keyboard.press('Enter');
      await expect(dialog(page)).toHaveAccessibleName('Which text is right?');
      await expect(dialog(page).getByRole('radiogroup')).toHaveAccessibleDescription(DIFFERENT);
      const radios = dialog(page).getByRole('radio');
      await expect(radios.first()).toBeFocused();
      await expect(apply(page)).toBeDisabled();
      await page.keyboard.press('Escape');
      await expect(dialog(page)).toHaveCount(0);
      await expect(marker).toBeFocused();

      await page.keyboard.press('Enter');
      await expect(radios.first()).toBeFocused();
      await page.keyboard.press('ArrowDown');
      await expect(dialog(page).getByRole('radio', { name: 'Green apples' })).toBeChecked();
      await expect(apply(page)).toBeEnabled();
      await push(page, 'Orchard', ['Yellow apples', 'Pears'], { base });
      await fetchChanges(page);
      await expect(dialog(page).locator('label')).toHaveText(['Red apples', 'Green apples', 'Yellow apples', 'Keep all as entries']);
      await expect(dialog(page).getByRole('radio', { checked: true })).toHaveCount(0);
      await expect(apply(page)).toBeDisabled();
      await expect(dialog(page).getByRole('radio', { name: 'Green apples' })).toBeFocused();

      await page.keyboard.press('ArrowDown');
      await page.keyboard.press('ArrowDown');
      await expect(dialog(page).getByRole('radio', { name: 'Keep all as entries' })).toBeChecked();
      await page.keyboard.press('Tab');
      await expect(dialog(page).getByRole('button', { name: 'Later' })).toBeFocused();
      await page.keyboard.press('Tab');
      await page.keyboard.press('Enter');
      await expect(dialog(page)).toHaveCount(0);
      await expect(openEntries(page)).toHaveText(['Green apples', 'Yellow apples', 'Pears', 'Plums']);
      await expect(page.getByRole('button', { name: 'Edit Red apples' })).toBeFocused();
      await expect(synced(page)).toBeVisible();
      await expect(page.locator('.conflict')).toHaveCount(0);
      const all = ['Red apples', 'Green apples', 'Yellow apples', 'Pears', 'Plums'];
      expect(await onPhone(page, base)).toMatchObject({ texts: all, conflicts: 0 });
    });

    test('two titles, and entries that one device deleted', async ({ page }) => {
      const base = await push(page, 'Garden', ['Spade', 'Rake', 'Hose']);
      await push(page, 'Balcony', [undefined, undefined, 'Hose'], { base });
      await push(page, 'Terrace', ['Shovel', 'Broom', 'Hose'], { base });
      await signIn(page, `checklists/${base.itemId}`);
      await detail(page).getByRole('button', { name: DIFFERENT, exact: true }).click();
      await expect(dialog(page)).toHaveAccessibleName('Which title is right?');
      await expect(dialog(page).locator('label')).toHaveText(['Balcony', 'Terrace']);
      await choose(page, 'Terrace');
      await expect(page.getByRole('heading', { name: 'Terrace', level: 1 })).toBeVisible();
      await expect(page.getByRole('button', { name: 'More' })).toBeFocused();

      await page.getByRole('button', { name: 'Shovel: changed differently' }).click();
      await expect(dialog(page)).toHaveAccessibleName('Keep or delete?');
      await expect(dialog(page)).toContainText('One device deleted “Shovel”, another one changed it.');
      await choose(page, 'Delete');
      await expect(openEntries(page)).toHaveText(['Broom', 'Hose']);
      await expect(page.getByRole('button', { name: 'Broom: changed differently' })).toBeFocused();
      await expect(page.getByRole('status').filter({ hasText: 'Deleted: Shovel' })).toHaveCount(1);
      await page.keyboard.press('Enter');
      await choose(page, 'Keep');
      await expect(page.getByRole('button', { name: 'Edit Broom' })).toBeFocused();
      await expect(synced(page)).toBeVisible();
      expect(await onPhone(page, base)).toEqual({ title: 'Terrace', texts: ['Broom', 'Hose'], deleted: false, conflicts: 0 });
    });

    test('a Checklist that one device deleted stays or goes', async ({ page }) => {
      const kept = await push(page, 'Cellar', ['One']);
      const gone = await push(page, 'Loft', ['One']);
      for (const [title, base] of [['Cellar', kept], ['Loft', gone]] as const) {
        await push(page, title, ['One'], { base, deleted: true });
        await push(page, title, ['Two'], { base });
      }
      await signIn(page, 'checklists');
      for (const title of ['Cellar', 'Loft']) await expect(listRow(page, title).getByRole('img', { name: DIFFERENT })).toBeVisible();
      const marker = detail(page).getByRole('button', { name: DIFFERENT, exact: true });
      await page.getByRole('link', { name: 'Cellar' }).click();
      await marker.click();
      await expect(dialog(page)).toContainText('One device deleted this checklist, another one changed it.');
      await choose(page, 'Keep');
      await expect(synced(page)).toBeVisible();
      expect(await onPhone(page, kept)).toMatchObject({ title: 'Cellar', texts: ['Two'], deleted: false, conflicts: 0 });

      await page.getByRole('link', { name: 'Checklists' }).first().click();
      await page.getByRole('link', { name: 'Loft' }).click();
      await marker.click();
      await choose(page, 'Delete');
      await expect(page).toHaveURL(/\/app\/checklists$/);
      await expect(page.getByRole('heading', { name: 'Checklists', level: 1 })).toBeFocused();
      await expect(page.getByRole('link', { name: 'Loft' })).toHaveCount(0);
      await expect.poll(async () => (await onPhone(page, gone)).deleted).toBe(true);
    });

    test('two whole Checklists, and versions that only a newer Web App can show', async ({ page }) => {
      const base = await push(page, 'Kitchen', ['Flour']);
      // Without a common ancestor the Core cannot merge.
      await push(page, 'Bakery', ['Yeast', 'Salt'], { base, parent_id: null });
      const unreadable = await push(page, 'Future', ['Jetpack']);
      await push(page, 'Future', ['Hoverboard'], { base: unreadable, parent_id: null, encoding: 'json-2' });
      await signIn(page, `checklists/${unreadable.itemId}`);
      const marker = detail(page).getByRole('button', { name: DIFFERENT, exact: true });
      await marker.click();
      await expect(dialog(page)).toContainText('You need a newer version of the Web App to decide. Until then all versions are kept.');
      await expect(dialog(page).getByRole('radio')).toHaveCount(0);
      await dialog(page).getByRole('button', { name: 'Close' }).click();
      await expect(marker).toBeFocused();

      await page.getByRole('link', { name: 'Checklists' }).first().click();
      await page.getByRole('link', { name: 'Kitchen' }).click();
      await marker.click();
      await expect(dialog(page)).toHaveAccessibleName('Which version is right?');
      await expect(dialog(page).getByRole('radio', { name: 'Bakery' })).toHaveAccessibleDescription(/Yeast\s*Salt/);
      await choose(page, 'Bakery');
      await expect(page.getByRole('heading', { name: 'Bakery', level: 1 })).toBeVisible();
      await expect(openEntries(page)).toHaveText(['Yeast', 'Salt']);
      await expect(synced(page)).toBeVisible();
      expect(await onPhone(page, base)).toMatchObject({ title: 'Bakery', texts: ['Yeast', 'Salt'], conflicts: 0 });
    });

    test('after a restart without a network, in two tabs, and against another decision of the phone', async ({ playwright }, testInfo) => {
      test.setTimeout(90_000);
      let { context, profile, problems } = await support.openProfile(playwright, testInfo);
      try {
        let page = await context.newPage();
        await support.addPasskey(page);
        await page.goto('favicon.svg');
        const base = await push(page, 'Harbor', ['Boat', 'Rope']);
        const red = await push(page, 'Harbor', ['Red boat', 'Rope'], { base });
        await push(page, 'Harbor', ['Blue boat', 'Rope'], { base });
        const address = `checklists/${base.itemId}`;
        await page.goto(address);
        await page.getByRole('checkbox', { name: 'Remember me' }).check();
        await support.pressSignIn(page);
        await expect(openEntries(page)).toHaveText(['Red boat', 'Rope']);
        await expectProgramFiles(page);
        await context.close();
        expect(problems).toEqual([]);

        ({ context, problems } = await support.openProfile(playwright, testInfo, profile));
        await context.setOffline(true);
        page = await context.newPage();
        const other = await context.newPage();
        for (const tab of [page, other]) {
          await tab.goto(address);
          await tab.getByRole('button', { name: 'Red boat: changed differently' }).click();
          await dialog(tab).getByRole('radio', { name: 'Blue boat' }).check();
        }
        await apply(page).click();
        await expect(openEntries(page)).toHaveText(['Blue boat', 'Rope']);
        // The other tab learns of the decision, and nothing opens there by itself.
        await expect(dialog(other)).toHaveCount(0);
        await expect(openEntries(other)).toHaveText(['Blue boat', 'Rope']);
        await expect(detail(other).getByRole('img', { name: 'Waiting for the sync' })).toBeVisible();

        // Meanwhile the phone changed the same text again.
        const phonePage = await context.newPage();
        await context.setOffline(false);
        await phonePage.goto('favicon.svg');
        await push(phonePage, 'Harbor', ['Small red boat', 'Rope'], { base: red });
        await page.bringToFront();
        await fetchChanges(page);
        await expect(page.getByRole('button', { name: 'Everything is synced' })).toBeVisible();
        await expect(synced(page)).toBeVisible();
        const marker = page.getByRole('button', { name: /boat: changed differently/ });
        await marker.click();
        await expect(dialog(page).locator('label').filter({ hasText: 'boat' })).toHaveCount(2);
        const shown = await dialog(page).locator('label').allInnerTexts();
        expect(shown.slice(0, 2).toSorted()).toEqual(['Blue boat', 'Small red boat']);
        await choose(page, 'Keep all as entries');
        await expect(openEntries(page)).toHaveCount(3);
        await context.close();
        expect(problems).toEqual([]);
      } finally {
        await context.close();
        await rm(profile, { recursive: true, force: true });
      }
    });

    test('a full storage loses no decision', async ({ page }) => {
      const base = await push(page, 'Attic', ['Box']);
      await push(page, 'Attic', ['Red box'], { base });
      await push(page, 'Attic', ['Blue box'], { base });
      await support.addPasskey(page);
      await page.goto(`checklists/${base.itemId}`);
      await page.getByRole('checkbox', { name: 'Remember me' }).check();
      await support.pressSignIn(page);
      await page.getByRole('button', { name: 'Red box: changed differently' }).click();
      await page.evaluate(() => {
        const { put } = IDBObjectStore.prototype;
        IDBObjectStore.prototype.put = () => {
          IDBObjectStore.prototype.put = put; // the next attempt works
          throw new DOMException('', 'QuotaExceededError');
        };
      });
      await dialog(page).getByRole('radio', { name: 'Blue box' }).check();
      await apply(page).click();
      await expect(dialog(page).getByRole('alert')).toContainText('The browser could not store this change.');
      await apply(page).click();
      await expect(dialog(page)).toHaveCount(0);
      await expect(openEntries(page)).toHaveText(['Blue box']);
    });

    for (const colorScheme of ['light', 'dark'] as const) {
      test(`the dialogs fit into every width with ${colorScheme} colors, also with large text`, async ({ page }) => {
        const long = 'A long text '.repeat(20).trim();
        const texts = await push(page, 'Fitting', ['Short', 'Other']);
        await push(page, 'Fitting', ['Shorter', 'Other'], { base: texts });
        await push(page, 'Fitting', [long, 'Other'], { base: texts });
        const whole = await push(page, `Whole ${colorScheme}`, Array.from({ length: 60 }, (_, number) => `Entry ${number}`));
        await push(page, 'Whole 2', [long], { base: whole, parent_id: null });
        await page.emulateMedia({ colorScheme });
        await signIn(page, `checklists/${texts.itemId}`);
        const check = async (marker: string) => {
          for (const fontSize of ['100%', '200%']) {
            await page.evaluate((fontSize) => void (document.documentElement.style.fontSize = fontSize), fontSize);
            for (const { width, height } of support.widths) {
              await page.setViewportSize({ width, height });
              await page.getByRole('button', { name: marker }).click();
              await expectUsable(page);
              await dialog(page).getByRole('radio').last().check();
              await expect(apply(page)).toBeEnabled();
              await expect(apply(page)).toBeInViewport({ ratio: 1 });
              await expectUsable(page);
              await page.keyboard.press('Escape');
            }
          }
          await page.evaluate(() => void (document.documentElement.style.fontSize = ''));
        };
        await check('Shorter: changed differently');
        await page.setViewportSize({ width: 1280, height: 800 });
        await page.getByRole('link', { name: `Whole ${colorScheme}` }).click();
        await check(DIFFERENT);
      });
    }

    test.describe('in German', () => {
      test.use({ locale: 'de-DE' });

      test('the dialog is German', async ({ page }) => {
        const base = await push(page, 'Reise', ['Zelt']);
        await push(page, 'Reise', [undefined], { base });
        await push(page, 'Reise', ['Zelt mit Boden'], { base });
        await signIn(page, `checklists/${base.itemId}`);
        await page.getByRole('button', { name: 'Zelt mit Boden: auf zwei Geräten verschieden geändert, entscheiden' }).click();
        await expect(dialog(page)).toHaveAccessibleName('Behalten oder löschen?');
        await expect(dialog(page)).toContainText('Ein Gerät hat „Zelt mit Boden“ gelöscht, ein anderes hat den Eintrag geändert.');
        await expect(dialog(page).locator('label')).toHaveText(['Behalten', 'Löschen']);
        await expect(dialog(page).getByRole('button')).toHaveText(['Später', 'Übernehmen']);
      });
    });
  });
}
