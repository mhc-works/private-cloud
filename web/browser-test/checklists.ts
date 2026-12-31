import { randomUUID } from 'node:crypto';
import { rm } from 'node:fs/promises';

import { expect, type BrowserContext, type Page, type PlaywrightWorkerArgs, type TestInfo, type TestType } from '@playwright/test';

/** What web-app.spec.ts already has: one stack knows one Setup, so the tests of all areas run in that file. */
interface Support {
  test: TestType<any, any>;
  widths: { width: number; height: number }[];
  nothingStored: object;
  /** Signs in at the address. */
  signIn(page: Page, address: string): Promise<void>;
  pressSignIn(page: Page): Promise<void>;
  askAsPhone(page: Page, method: string, path: string, body?: object): Promise<any>;
  expectUsable(page: Page): Promise<void>;
  storedData(page: Page): Promise<object>;
  openProfile(
    playwright: PlaywrightWorkerArgs['playwright'],
    testInfo: TestInfo,
  ): Promise<{ context: BrowserContext; profile: string; problems: string[] }>;
  expectNoTrace(profile: string, texts: string[]): Promise<void>;
}

interface PhoneChecklist {
  id: string;
  revisionId: string;
}

export function testChecklists(support: Support): void {
  const { test, signIn, pressSignIn, askAsPhone, expectUsable } = support;

  const openEntries = (page: Page) => page.locator('app-checklist-detail ul.open li');
  const checkedEntries = (page: Page) => page.locator('app-checklist-detail ul:not(.open) li');
  const newEntry = (page: Page) => page.getByLabel('New entry');
  const dialog = (page: Page) => page.getByRole('dialog');

  async function expectSynced(page: Page): Promise<void> {
    await expect(page.locator('app-checklist-detail').getByRole('img', { name: 'Synced', exact: true })).toBeVisible();
  }

  async function createChecklist(page: Page, title: string, entries: string[]): Promise<void> {
    await page.getByRole('button', { name: 'New checklist' }).click();
    await expect(dialog(page).getByLabel('Title')).toBeFocused();
    await page.keyboard.type(title);
    await page.keyboard.press('Enter');
    await expect(page.getByRole('heading', { name: title, level: 1 })).toBeFocused();
    await newEntry(page).click();
    for (const entry of entries) {
      await page.keyboard.type(entry);
      await page.keyboard.press('Enter');
    }
    await expect(openEntries(page)).toHaveText(entries);
    if (entries.length > 0) await expect(newEntry(page)).toBeFocused();
  }

  async function choose(page: Page, action: string): Promise<void> {
    await page.getByRole('button', { name: 'More' }).click();
    await page.getByRole('menuitem', { name: action }).click();
  }

  /** The phone sends one Revision; with `base` it changes an existing Checklist. */
  async function pushFromPhone(page: Page, title: string, texts: string[], base?: PhoneChecklist): Promise<PhoneChecklist> {
    const checklist = { id: base?.id ?? randomUUID(), revisionId: randomUUID() };
    const entries = texts.map((text, index) => ({
      id: `entry-${index}`,
      text,
      checked: { value: false, changed_at: 1 },
      position: { value: index + 1, changed_at: 1 },
    }));
    const { results } = await askAsPhone(page, 'POST', '/sync/push', {
      revisions: [
        {
          id: checklist.revisionId,
          item_id: checklist.id,
          module: 'checklists',
          item_type: 'checklist',
          encoding: 'json',
          content: JSON.stringify({ title, entries }),
          deleted: false,
          parent_id: base?.revisionId ?? null,
        },
      ],
    });
    expect(results[0].rejection).toBeNull();
    return checklist;
  }

  /** What the phone gets from the Core: the entries that are not deleted, in the order of the positions. */
  async function entriesOnPhone(page: Page, title: string): Promise<string[] | undefined> {
    let since = 0;
    for (;;) {
      const changes = await askAsPhone(page, 'GET', `/sync/changes?since=${since}`);
      for (const { revision } of changes.items) {
        const content = JSON.parse(revision.content);
        if (revision.deleted || content.title !== title) continue;
        return content.entries
          .toSorted((one: any, other: any) => one.position.value - other.position.value)
          .map((entry: any) => (entry.checked.value ? `✓ ${entry.text}` : entry.text));
      }
      if (!changes.has_more) return undefined;
      since = changes.last_change;
    }
  }

  test.describe('Checklists', () => {
    test('Enter begins the next entry, and checked entries move below the open ones', async ({ page }) => {
      await signIn(page, 'checklists');
      await createChecklist(page, 'Trip', ['Passport', 'Tent', 'Camera']);
      await expect(page).toHaveURL(/\/app\/checklists\/[0-9a-f-]{36}$/);
      await expect(page).toHaveTitle('Checklist');

      // An empty entry, a line break, and the Enter that only ends a composition
      await page.keyboard.press('Enter');
      await page.keyboard.type('Stove');
      await page.keyboard.press('Shift+Enter');
      await page.keyboard.type('with gas');
      await expect(newEntry(page)).toHaveValue('Stove\nwith gas');
      await newEntry(page).dispatchEvent('keydown', { key: 'Enter', isComposing: true });
      await expect(openEntries(page)).toHaveText(['Passport', 'Tent', 'Camera']);
      await page.keyboard.press('Enter');
      await expect(openEntries(page)).toHaveText(['Passport', 'Tent', 'Camera', 'Stove\nwith gas']);

      const tent = page.getByRole('checkbox', { name: 'Tent' });
      await tent.focus();
      await page.keyboard.press('Space');
      await expect(page.getByRole('heading', { name: 'Checked', level: 2 })).toBeVisible();
      await expect(checkedEntries(page)).toHaveText(['Tent']);
      await expect(checkedEntries(page).locator('label span')).toHaveCSS('text-decoration-line', 'line-through');
      await expect(openEntries(page)).toHaveText(['Passport', 'Camera', 'Stove\nwith gas']);
      await expect(page.getByRole('checkbox', { name: 'Camera' })).toBeFocused();
      await expect(page.getByRole('status').filter({ hasText: 'Checked: Tent' })).toHaveCount(1);

      await expectSynced(page);
      expect(await entriesOnPhone(page, 'Trip')).toEqual(['Passport', '✓ Tent', 'Camera', 'Stove\nwith gas']);

      // While reordering, all entries are in the stored order. A step passes one of them.
      await choose(page, 'Reorder');
      await expect(openEntries(page)).toHaveText(['Passport', 'Tent', 'Camera', 'Stove\nwith gas']);
      await page.getByRole('button', { name: 'Move Camera up' }).click();
      await expect(openEntries(page)).toHaveText(['Passport', 'Camera', 'Tent', 'Stove\nwith gas']);
      await expect(page.getByRole('button', { name: 'Move Camera up' })).toBeFocused();
      await page.keyboard.press('Enter');
      await page.keyboard.press('Enter'); // at the start already
      await expect(openEntries(page)).toHaveText(['Camera', 'Passport', 'Tent', 'Stove\nwith gas']);
      await expect(page.getByRole('button', { name: 'Move Camera up' })).toBeFocused();
      await page.getByRole('button', { name: 'Done reordering' }).click();
      await expect(page.getByRole('button', { name: 'More' })).toBeFocused();

      // Asks first
      await choose(page, 'Reset check marks');
      await dialog(page).getByRole('button', { name: 'Cancel' }).click();
      await expect(checkedEntries(page)).toHaveCount(1);
      await choose(page, 'Reset check marks');
      await dialog(page).getByRole('button', { name: 'Reset' }).click();
      await expect(openEntries(page)).toHaveText(['Camera', 'Passport', 'Tent', 'Stove\nwith gas']);
      await expect(page.getByRole('heading', { name: 'Checked' })).toHaveCount(0);
      await expectSynced(page);
      expect(await entriesOnPhone(page, 'Trip')).toEqual(['Camera', 'Passport', 'Tent', 'Stove\nwith gas']);
    });

    test('pasted lines become entries, and a text that does not fit stays in the field', async ({ page, context }) => {
      await context.grantPermissions(['clipboard-read', 'clipboard-write']);
      await signIn(page, 'checklists');
      await createChecklist(page, 'Pasted', []);
      const paste = async (text: string) => {
        await page.evaluate((copied) => navigator.clipboard.writeText(copied), text);
        await newEntry(page).click();
        await page.keyboard.press('Control+V');
      };
      await paste('Flour\r\n\r\n  Sugar \nMilk\n');
      await expect(openEntries(page)).toHaveText(['Flour', 'Sugar', 'Milk']);
      await expect(page.getByRole('status').filter({ hasText: '3 entries added.' })).toHaveCount(1);
      await expect(newEntry(page)).toHaveValue('');
      await expect(newEntry(page)).toBeFocused();
      await paste('Eggs\n');
      await expect(newEntry(page)).toHaveValue('Eggs\n');
      await expect(openEntries(page)).toHaveCount(3);

      const long = 'x'.repeat(300_000);
      await newEntry(page).fill(long);
      await page.getByRole('button', { name: 'Add' }).click();
      await expect(page.getByRole('alert')).toHaveText('The checklist would become too large.');
      await expect(newEntry(page)).toHaveValue(long);
      await expect(openEntries(page)).toHaveCount(3);
      await newEntry(page).fill('');
      await expectSynced(page);
    });

    test('changes without a network stay, wait and arrive later, and only they are a reason to warn', async ({ page, context }) => {
      await signIn(page, 'checklists');
      await createChecklist(page, 'Offline', ['Before']);
      await expectSynced(page);
      const warns = () => page.evaluate(() => !dispatchEvent(new Event('beforeunload', { cancelable: true })));
      expect(await warns()).toBe(false);

      await context.setOffline(true);
      await page.locator('nav').getByRole('link', { name: 'Checklists' }).first().click();
      await expect(page.getByRole('button', { name: 'No connection to the Core' })).toBeVisible();
      expect(await warns()).toBe(false);
      await page.getByRole('link', { name: 'Offline' }).click();
      await newEntry(page).fill('Without network');
      await page.keyboard.press('Enter');
      await page.getByRole('checkbox', { name: 'Before' }).check();
      await expect(checkedEntries(page)).toHaveText(['Before']);
      await expect(page.locator('app-checklist-detail').getByRole('img', { name: 'Waiting for the sync' })).toBeVisible();
      expect(await warns()).toBe(true);

      const cloud = page.getByRole('button', { name: 'No connection to the Core' });
      await cloud.click();
      await expect(dialog(page)).toContainText('1 checklist is waiting for the sync.');
      await page.keyboard.press('Escape');
      await expect(dialog(page)).toHaveCount(0);
      await expect(cloud).toBeFocused();

      await page.getByRole('link', { name: 'Account' }).click();
      await page.getByRole('button', { name: 'Sign out on this device' }).click();
      await expect(dialog(page)).toContainText('1 checklist has changes that the Core does not have yet.');
      await dialog(page).getByRole('button', { name: 'Cancel' }).click();
      await expect(page.getByRole('button', { name: 'Sign out on this device' })).toBeFocused();

      await context.setOffline(false);
      await page.getByRole('link', { name: 'Checklists' }).click();
      await expect(page.getByRole('heading', { name: 'Offline', level: 1 })).toBeVisible(); // where the User left the area
      await expectSynced(page);
      expect(await warns()).toBe(false);
      expect(await entriesOnPhone(page, 'Offline')).toEqual(['✓ Before', 'Without network']);
      await page.getByRole('link', { name: 'Account' }).click();
      await page.getByRole('button', { name: 'Sign out on this device' }).click();
      await expect(page.getByRole('heading', { name: 'Sign in', level: 1 })).toBeVisible();
    });

    test('a lost answer neither loses nor doubles an entry', async ({ page }) => {
      await signIn(page, 'checklists');
      await createChecklist(page, 'Interrupted', []);
      await expectSynced(page);
      let lost = 0;
      const devTools = await page.context().newCDPSession(page);
      devTools.on('Fetch.requestPaused', async ({ requestId }) => {
        await devTools.send('Fetch.failRequest', { requestId, errorReason: 'ConnectionReset' });
        lost++;
      });
      // The Core has done its work when the browser loses the answer.
      await devTools.send('Fetch.enable', { patterns: [{ urlPattern: '*/sync/push', requestStage: 'Response' }] });
      await newEntry(page).fill('Once');
      await page.keyboard.press('Enter');
      await expect.poll(() => lost).toBeGreaterThan(0);
      await expect(page.locator('app-checklist-detail').getByRole('img', { name: 'Waiting for the sync' })).toBeVisible();
      await devTools.send('Fetch.disable');
      await page.evaluate(() => document.dispatchEvent(new Event('visibilitychange')));
      await expectSynced(page);
      await expect(openEntries(page)).toHaveText(['Once']);
      expect(await entriesOnPhone(page, 'Interrupted')).toEqual(['Once']);
    });

    test('a change of the phone never takes away what the User types', async ({ page }) => {
      const checklist = await pushFromPhone(page, 'Shared', ['Bread', 'Butter']);
      await signIn(page, `checklists/${checklist.id}`);
      await expect(openEntries(page)).toHaveText(['Bread', 'Butter']);
      await newEntry(page).fill('Half a wo');
      await page.getByRole('button', { name: 'Edit Bread' }).click();
      const field = dialog(page).getByLabel('Text');
      await expect(field).toBeFocused();
      await field.fill('Rye bread');

      await pushFromPhone(page, 'Shared', ['White bread', 'Butter', 'Jam'], checklist);
      await page.evaluate(() => document.dispatchEvent(new Event('visibilitychange')));
      await expect(openEntries(page)).toHaveText(['White bread', 'Butter', 'Jam']);
      await expect(field).toHaveValue('Rye bread');
      await page.keyboard.press('Enter');
      await expect(dialog(page).getByRole('alert')).toContainText('changed this to “White bread”');
      await page.keyboard.press('Enter');
      await expect(dialog(page)).toHaveCount(0);
      await expect(openEntries(page)).toHaveText(['Rye bread', 'Butter', 'Jam']);
      await expect(page.getByRole('button', { name: 'Edit Rye bread' })).toBeFocused();

      await page.getByRole('link', { name: 'Today' }).click();
      await page.getByRole('link', { name: 'Checklists' }).click();
      await expect(newEntry(page)).toHaveValue('Half a wo');

      // Deleting an entry moves the focus to the next one.
      await page.getByRole('button', { name: 'Edit Butter' }).click();
      await dialog(page).getByRole('button', { name: 'Delete' }).click();
      await expect(openEntries(page)).toHaveText(['Rye bread', 'Jam']);
      await expect(page.getByRole('button', { name: 'Edit Jam' })).toBeFocused();

      await choose(page, 'Rename');
      await dialog(page).getByLabel('Title').fill('Breakfast');
      await page.keyboard.press('Enter');
      await expect(page.getByRole('heading', { name: 'Breakfast', level: 1 })).toBeVisible();
      await expect(page.getByRole('button', { name: 'More' })).toBeFocused();
      await expectSynced(page);

      await choose(page, 'Delete checklist');
      await expect(dialog(page)).toContainText('Delete “Breakfast” on all your devices?');
      await dialog(page).getByRole('button', { name: 'Delete' }).click();
      await expect(page).toHaveURL(/\/app\/checklists$/);
      await expect(page.getByRole('heading', { name: 'Checklists', level: 1 })).toBeFocused();
      await expect(page.getByRole('link', { name: 'Breakfast' })).toHaveCount(0);
      await expect.poll(() => entriesOnPhone(page, 'Breakfast')).toBeUndefined();
      // The same answer as for the Checklist of somebody else
      for (const id of [checklist.id, randomUUID()]) {
        await page.goto(`checklists/${id}`);
        await pressSignIn(page);
        await expect(page.getByText('This checklist does not exist any more.')).toBeVisible();
      }
    });

    test('a Checklist with an open Conflict is marked and stays usable', async ({ page }) => {
      const first = await pushFromPhone(page, 'Contested', ['Apples', 'Pears']);
      await pushFromPhone(page, 'Contested', ['Red apples', 'Pears'], first);
      await pushFromPhone(page, 'Contested', ['Green apples', 'Pears'], first);
      await signIn(page, 'checklists');
      const row = page.locator('app-checklist-list li').filter({ hasText: 'Contested' });
      await expect(row.getByRole('img', { name: 'Changed differently on two devices' })).toBeVisible();
      await row.getByRole('link').click();
      await expect(openEntries(page)).toHaveCount(2);
      await expect(openEntries(page).first().getByRole('img', { name: 'Changed differently on two devices' })).toBeVisible();
      await expect(openEntries(page).first().getByRole('button')).toHaveCount(0);

      await newEntry(page).fill('Plums');
      await page.keyboard.press('Enter');
      await page.getByRole('checkbox', { name: 'Pears' }).check();
      await expectSynced(page);
      const changes = await askAsPhone(page, 'GET', '/sync/changes?since=0');
      const contested = changes.items.find(({ id }: { id: string }) => id === first.id);
      expect(contested.conflicts).toHaveLength(1);
      expect(contested.conflicts[0].versions).toMatchObject([{ content: '"Green apples"' }]);
      expect(JSON.parse(contested.revision.content).entries.map(({ text }: { text: string }) => text)).toEqual(
        expect.arrayContaining(['Red apples', 'Pears', 'Plums']),
      );
    });

    test('a content of a newer version is shown as such, and nothing changes it', async ({ page }) => {
      const id = randomUUID();
      const revision = { id: randomUUID(), item_id: id, module: 'checklists', item_type: 'checklist', deleted: false };
      await askAsPhone(page, 'POST', '/sync/push', { revisions: [{ ...revision, encoding: 'json-2', content: '{"new":1}', parent_id: null }] });
      await signIn(page, `checklists/${id}`);
      await expect(page.locator('app-checklist-detail').getByText('needs a newer version of the Web App')).toBeVisible();
      await page.getByRole('button', { name: 'More' }).click();
      await expect(page.getByRole('menuitem')).toHaveText(['Delete checklist']);
      await page.getByRole('menuitem').click();
      await dialog(page).getByRole('button', { name: 'Delete' }).click();
      await expect(page).toHaveURL(/\/app\/checklists$/);
      await expect(page.getByText('needs a newer version of the Web App')).toHaveCount(0);
      await expect(page.getByRole('button', { name: 'Everything is synced' })).toBeVisible();
    });

    test('a Session that ends takes no change with it', async ({ page, context }) => {
      await signIn(page, 'checklists');
      await createChecklist(page, 'Kept', []);
      await expectSynced(page);
      await context.setOffline(true);
      await newEntry(page).fill('Unsent');
      await page.keyboard.press('Enter');
      await expect(openEntries(page)).toHaveText(['Unsent']);
      const otherPage = await page.context().browser()!.newPage({ baseURL: new URL('/app/', page.url()).href });
      await otherPage.goto('favicon.svg');
      for (const session of await askAsPhone(otherPage, 'GET', '/sessions')) {
        if (!session.is_current) await askAsPhone(otherPage, 'DELETE', `/sessions/${session.id}`);
      }
      await context.setOffline(false);

      await expect(page.getByRole('heading', { name: 'Sign in', level: 1 })).toBeVisible();
      await expect(page.getByText('This tab still has changes that the Core does not have yet.')).toBeVisible();
      await expect(page.getByText('Unsent')).toHaveCount(0);

      // Somebody else signs in; one stack has only one User.
      await page.route('**/me', (route) => route.fulfill({ json: { id: randomUUID(), name: 'Grace Hopper' } }));
      await pressSignIn(page);
      await expect(page.getByRole('heading', { name: 'Whose data is this?', level: 1 })).toBeFocused();
      await expect(page.getByText('The Core may lack 1 checklist of theirs.')).toBeVisible();
      await expect(page.getByText('Unsent')).toHaveCount(0);
      await expectUsable(page);
      await page.getByRole('main').getByRole('button', { name: 'Sign out' }).click();
      await expect(page.getByRole('heading', { name: 'Sign in', level: 1 })).toBeVisible();
      await page.unroute('**/me');

      await pressSignIn(page);
      await expect(openEntries(page)).toHaveText(['Unsent']);
      await expectSynced(page);
      expect(await entriesOnPhone(otherPage, 'Kept')).toEqual(['Unsent']);
      await otherPage.close();
    });

    test('Today shows the Checklists edited last', async ({ page }) => {
      await page.waitForTimeout(1_000); // the Core counts whole seconds
      await pushFromPhone(page, 'Newest', ['One']);
      await signIn(page, 'today');
      await expect(page.locator('app-checklist-list a').first()).toContainText('Newest');
      await expect(page.locator('app-checklist-list a').first()).toContainText('0 of 1 checked');
      expect(await page.locator('app-checklist-list a').count()).toBeLessThanOrEqual(5);
      await page.locator('app-checklist-list a').first().click();
      await expect(page.getByRole('heading', { name: 'Newest', level: 1 })).toBeFocused();
      await page.goBack();
      await expect(page.getByRole('heading', { name: 'Today', level: 1 })).toBeFocused();
    });

    for (const colorScheme of ['light', 'dark'] as const) {
      test(`list and Checklist fit into every width with ${colorScheme} colors`, async ({ page }) => {
        await page.emulateMedia({ colorScheme });
        await signIn(page, 'checklists');
        await createChecklist(page, `Width ${colorScheme}`, ['First', 'Second with a long text '.repeat(8).trim()]);
        await page.getByRole('checkbox', { name: 'First' }).check();
        const list = page.getByRole('region', { name: 'Checklists' });
        for (const { width, height } of support.widths) {
          await page.setViewportSize({ width, height });
          await expect(list).toBeVisible({ visible: width >= 1024 });
          await expect(page.getByRole('navigation', { name: 'Path' })).toContainText(/Checklists\s*›\s*Width/);
          await expectUsable(page);
          await page.getByRole('button', { name: 'Edit First' }).click();
          await expect(dialog(page).getByLabel('Text')).toBeFocused();
          await expectUsable(page);
          await page.keyboard.press('Escape');
          await choose(page, 'Reorder');
          await expect(openEntries(page)).toHaveCount(2);
          await expectUsable(page);
          await page.getByRole('button', { name: 'Done reordering' }).click();
        }
        await page.setViewportSize({ width: 1024, height: 768 });
        await expect(list).toBeVisible();
        await expect(list.getByRole('link', { name: `Width ${colorScheme}` })).toHaveAttribute('aria-current', 'page');
        await expectUsable(page);
      });
    }

    test('Checklists leave nothing behind in the browser', async ({ playwright }, testInfo) => {
      test.setTimeout(90_000);
      const { context, profile, problems } = await support.openProfile(playwright, testInfo);
      try {
        const page = await context.newPage();
        await signIn(page, 'checklists');
        await createChecklist(page, 'Secretlist', ['Secretentry']);
        await newEntry(page).fill('Secretdraft');
        await expectSynced(page);
        expect(await support.storedData(page)).toEqual(support.nothingStored);
        expect(JSON.stringify(await page.evaluate(() => history.state))).not.toContain('Secret');
        // The browser can keep the page as it is for "Back".
        const keptPage = await page.evaluate(() => {
          dispatchEvent(new PageTransitionEvent('pagehide', { persisted: true }));
          return document.documentElement.outerHTML;
        });
        expect(keptPage).not.toContain('Secret');
        await expect(page.getByRole('heading', { name: 'Sign in', level: 1 })).toBeVisible();
        await context.close();
        await support.expectNoTrace(profile, ['Secretlist', 'Secretentry', 'Secretdraft']);
        expect(problems).toEqual([]);
      } finally {
        await context.close();
        await rm(profile, { recursive: true, force: true });
      }
    });

    test.describe('in German', () => {
      test.use({ locale: 'de-DE' });

      test('the Checklists are German', async ({ page }) => {
        const checklist = await pushFromPhone(page, 'Reise', ['Zelt']);
        await signIn(page, `checklists/${checklist.id}`);
        await page.getByRole('checkbox', { name: 'Zelt' }).check();
        await expect(page.getByRole('heading', { name: 'Abgehakt' })).toBeVisible();
        await expect(page.getByLabel('Neuer Eintrag')).toBeVisible();
        await expect(page.locator('app-checklist-detail').getByRole('img', { name: 'Abgeglichen' })).toBeVisible();
      });
    });
  });
}
