import { execFileSync } from 'node:child_process';
import { createHash, randomUUID } from 'node:crypto';
import { mkdir, mkdtemp, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

import { expect, type Page } from '@playwright/test';

import { createChecklist, newEntry, phoneOf, type Support } from './support.ts';

/** Until the service worker has all program files. */
export async function expectProgramFiles(page: Page): Promise<void> {
  await expect
    .poll(
      () =>
        page.evaluate(async () => {
          const files = [];
          for (const name of await caches.keys()) {
            if (name.endsWith(':cache')) files.push(...(await (await caches.open(name)).keys()).map(({ url }) => new URL(url).pathname));
          }
          return files.sort().map((path) => path.replace(/-[A-Z0-9]{8}\./, '.'));
        }),
      { timeout: 15_000 }, // the service worker of Angular fetches them when it is idle, at the latest after 5 seconds
    )
    .toEqual(['/app/favicon.svg', '/app/index.html', '/app/main.js', '/app/styles.css']);
}

/** The Session with "Remember me": storage, several tabs, start without a network, new versions, installation. */
export function testRememberMe(support: Support): void {
  const { test, pressSignIn, expectSignIn } = support;
  const { entriesOf } = phoneOf(support);

  const entries = (page: Page) => page.locator('app-checklist-detail ul.open li');
  const box = (page: Page) => page.getByRole('checkbox', { name: 'Remember me' });
  const synced = (page: Page) => page.locator('app-checklist-detail').getByRole('img', { name: 'Synced', exact: true });
  const waiting = (page: Page) => page.locator('app-checklist-detail').getByRole('img', { name: 'Waiting for the sync' });

  async function signInRemembered(page: Page, address: string): Promise<void> {
    await support.addPasskey(page);
    await page.goto(address);
    await expect(box(page)).not.toBeChecked();
    await box(page).check();
    await pressSignIn(page);
  }

  async function add(page: Page, text: string): Promise<void> {
    await newEntry(page).fill(text);
    await page.keyboard.press('Enter');
  }

  async function signOut(page: Page): Promise<void> {
    await page.getByRole('link', { name: 'Account' }).click();
    await page.getByRole('button', { name: 'Sign out on this device' }).click();
  }

  const databases = (page: Page) => page.evaluate(async () => (await indexedDB.databases()).map(({ name }) => name));

  test.describe('Remember me', () => {
    test('after a restart without a network everything can be read and changed, and goes out later', async ({ playwright }, testInfo) => {
      test.setTimeout(120_000);
      let { context, profile, problems } = await support.openProfile(playwright, testInfo);
      const restart = async () => {
        await context.close();
        expect(problems).toEqual([]);
        ({ context, problems } = await support.openProfile(playwright, testInfo, profile));
      };
      try {
        let page = await context.newPage();
        const completion = page.waitForRequest('**/sign-in/complete');
        await signInRemembered(page, 'checklists');
        expect((await completion).postDataJSON()).toMatchObject({ is_persistent: true });
        await createChecklist(page, 'Journey');
        await add(page, 'Ticket');
        await expect(entries(page)).toHaveText(['Ticket']);
        await expect(synced(page)).toBeVisible();
        await expectProgramFiles(page);
        const address = page.url();
        // Cookies, histories and the other storages stay as empty as without the box.
        expect(await support.storedData(page)).toEqual({
          ...support.nothingStored,
          databases: ['private-cloud'],
          caches: expect.any(Array),
          serviceWorkers: 1,
        });
        await page.reload();
        await expect(entries(page)).toHaveText(['Ticket']);

        await restart();
        await context.setOffline(true);
        page = await context.newPage();
        await page.goto(address);
        await expect(entries(page)).toHaveText(['Ticket']);
        await expect(page.getByRole('button', { name: 'No connection to the Core' })).toBeVisible();
        await add(page, 'Sandwich');
        await expect(entries(page)).toHaveText(['Ticket', 'Sandwich']);
        await expect(waiting(page)).toBeVisible();
        expect(await page.evaluate(() => dispatchEvent(new Event('beforeunload', { cancelable: true })))).toBe(true);

        await restart();
        page = await context.newPage();
        await page.goto('checklists');
        await page.getByRole('link', { name: 'Journey' }).click();
        await expect(entries(page)).toHaveText(['Ticket', 'Sandwich']);
        await expect(synced(page)).toBeVisible();
        expect(await entriesOf(page, 'Journey')).toEqual(['Ticket', 'Sandwich']);
        expect(await support.devices(page)).toEqual(['Chrome (Linux)', support.phone]);

        // The same address outside of the Web App still comes from the Core.
        expect(await page.evaluate(async () => (await fetch('/status')).headers.get('Content-Type'))).toContain('json');
        const response = await page.goto('/status');
        expect(response!.fromServiceWorker()).toBe(false);

        await context.close();
        expect(problems).toEqual([]);
      } finally {
        await context.close();
        await rm(profile, { recursive: true, force: true });
      }
    });

    test('two tabs show the same, and changes at the same time are neither lost nor doubled', async ({ page, context }) => {
      await signInRemembered(page, 'checklists');
      await createChecklist(page, 'Together');
      const other = await context.newPage();
      await other.goto(page.url());
      await expect(synced(other)).toBeVisible();
      const texts = [0, 1, 2, 3, 4, 5].map((number) => `Entry ${number}`);
      await Promise.all([
        ...[page, other].map(async (tab, index) => {
          for (const text of texts.filter((_, number) => number % 2 === index)) {
            await add(tab, text);
            await expect(entries(tab).filter({ hasText: text })).toHaveCount(1);
          }
        }),
      ]);
      for (const tab of [page, other]) {
        await expect(entries(tab)).toHaveCount(texts.length);
        await expect(synced(tab)).toBeVisible();
        await expect(tab.getByRole('button', { name: 'Everything is synced' })).toHaveCount(1);
      }
      expect(await entries(other).allTextContents()).toEqual(await entries(page).allTextContents());
      expect((await entriesOf(other, 'Together'))?.toSorted()).toEqual(texts);

      // Half a text in the other tab is not lost by a change here.
      await newEntry(other).fill('Half a wo');
      await context.setOffline(true);
      await add(page, 'Offline');
      await expect(entries(other)).toHaveCount(texts.length + 1);
      await expect(waiting(other)).toBeVisible();
      await expect(newEntry(other)).toHaveValue('Half a wo');
      await context.setOffline(false);
      for (const tab of [page, other]) await expect(synced(tab)).toBeVisible();
    });

    test('a sign-out deletes everything in all tabs, also during a Sync', async ({ page, context }) => {
      await signInRemembered(page, 'checklists');
      await createChecklist(page, 'Deleted');
      const other = await context.newPage();
      await other.goto(page.url());
      await expect(synced(other)).toBeVisible();

      // The answer to the other tab arrives only after the sign-out.
      let release = () => {};
      const isSignedOut = new Promise<void>((resolve) => (release = resolve));
      const answered = other.waitForEvent('requestfinished', (request) => request.url().endsWith('/sync/push'));
      await other.route('**/sync/push', async (route) => {
        await isSignedOut;
        await route.continue().catch(() => undefined);
      });
      await add(other, 'Too late');
      await other.waitForRequest('**/sync/push');
      await expect(entries(page)).toHaveText(['Too late']);
      await signOut(page);
      await expect(page.getByRole('dialog')).toContainText('1 checklist has changes that the Core does not have yet.');
      await page.getByRole('button', { name: 'Delete and sign out' }).click();
      for (const tab of [page, other]) {
        await expectSignIn(tab);
        await expect(tab.getByRole('alert')).toHaveCount(0);
        await expect(tab.getByText('changes that the Core does not have yet')).toHaveCount(0);
        await expect(box(tab)).not.toBeChecked();
      }
      release();
      await answered;
      await other.waitForTimeout(500);
      for (const tab of [page, other]) expect(await databases(tab)).toEqual([]);
      await expect.poll(() => support.devices(page)).toEqual([support.phone]);
      await page.reload();
      await expectSignIn(page);
      expect(await databases(page)).toEqual([]);
    });

    test('a page kept for "Back" is empty, and right again afterwards', async ({ page, context }) => {
      await signInRemembered(page, 'checklists');
      await createChecklist(page, 'Backwards');
      const isShownAfter = (event: string) =>
        page.evaluate((event) => {
          dispatchEvent(new PageTransitionEvent(event, { persisted: true }));
          return document.documentElement.outerHTML.includes('Backwards');
        }, event);
      expect(await isShownAfter('pagehide')).toBe(false);
      await isShownAfter('pageshow');
      await expect(page.getByRole('heading', { name: 'Backwards', level: 1 })).toBeVisible();

      expect(await isShownAfter('pagehide')).toBe(false);
      const other = await context.newPage();
      await other.goto('account');
      await signOut(other);
      await expectSignIn(other);
      await isShownAfter('pageshow');
      await expectSignIn(page);
      expect(await databases(page)).toEqual([]);
    });

    test('a Session that ends in all tabs takes no change with it', async ({ page, context }) => {
      await signInRemembered(page, 'checklists');
      await createChecklist(page, 'Kept in the browser');
      const other = await context.newPage();
      await other.goto(page.url());
      await expect(synced(other)).toBeVisible();
      const endWithUnsent = async (text: string) => {
        await context.setOffline(true);
        await add(page, text);
        await expect(entries(page).filter({ hasText: text })).toHaveCount(1);
        const phonePage = await page.context().browser()!.newPage({ baseURL: new URL('/app/', page.url()).href });
        await phonePage.goto('favicon.svg');
        await support.endOtherSessions(phonePage);
        await phonePage.close();
        await context.setOffline(false);
        for (const tab of [page, other]) {
          await expectSignIn(tab);
          await expect(tab.getByRole('alert')).toContainText('Your Session is no longer valid');
          await expect(tab.getByText('This browser still has changes that the Core does not have yet.')).toBeVisible();
          await expect(tab.getByText(text)).toHaveCount(0);
        }
      };
      await endWithUnsent('With box');
      await box(page).check();
      await pressSignIn(page);
      for (const tab of [page, other]) {
        await expect(entries(tab)).toHaveText(['With box']);
        await expect(synced(tab)).toBeVisible();
      }
      expect(await entriesOf(page, 'Kept in the browser')).toEqual(['With box']);

      // Without the box the changes go out from the memory, and then nothing stays in the browser.
      await endWithUnsent('Without box');
      await page.reload();
      await expect(page.getByText('This browser still has changes')).toBeVisible();
      await pressSignIn(page);
      await expect(entries(page)).toHaveText(['With box', 'Without box']);
      await expect(synced(page)).toBeVisible();
      expect(await entriesOf(page, 'Kept in the browser')).toEqual(['With box', 'Without box']);
      await expect.poll(() => databases(page)).toEqual([]);
      await expectSignIn(other);
      await signOut(page);
      await expectSignIn(page);
    });

    test('another User decides before the changes of the previous one are deleted', async ({ page, context }) => {
      await signInRemembered(page, 'checklists');
      await createChecklist(page, 'Foreign');
      await page.route('**/sync/push', (route) => route.abort());
      await add(page, 'Unsent');
      await expect(waiting(page)).toBeVisible();
      await support.endOtherSessions(page);
      await page.unroute('**/sync/push');
      await page.evaluate(() => document.dispatchEvent(new Event('visibilitychange')));
      await expectSignIn(page);

      // One stack has only one User.
      await context.route('**/me', (route) => route.fulfill({ json: { id: randomUUID(), name: 'Grace Hopper' } }));
      const question = page.getByRole('heading', { name: 'Whose data is this?' });
      await box(page).check();
      await pressSignIn(page);
      await expect(question).toBeVisible();
      await expect(page.getByText('The Core may lack 1 checklist of theirs.')).toBeVisible();
      await page.getByRole('main').getByRole('button', { name: 'Sign out' }).click();
      await expectSignIn(page);
      await expect(page.getByText('This browser still has changes')).toBeVisible();
      expect(await databases(page)).toEqual(['private-cloud']);

      await pressSignIn(page);
      await expect(question).toBeVisible();
      await page.getByRole('button', { name: 'Delete and continue' }).click();
      await expect(question).toHaveCount(0);
      await expect.poll(() => databases(page)).toEqual([]);
    });

    test('a tab without the box and tabs with it do not mix', async ({ page, context }) => {
      await page.goto('checklists');
      const first = await context.newPage();
      await signInRemembered(first, 'checklists');
      // The tab at the sign-in follows; a new Session without the box needs a tab that already has one.
      await expect(page.getByRole('link', { name: 'Account' })).toBeVisible();
      await signOut(first);
      await expectSignIn(first);
      await expectSignIn(page);

      await support.addPasskey(page);
      await pressSignIn(page);
      await expectSignIn(first);
      expect(await databases(page)).toEqual([]);
      const remembering = await context.newPage();
      await signInRemembered(remembering, 'checklists');
      await expect(first.getByRole('link', { name: 'Account' })).toBeVisible();
      expect(await support.devices(page)).toEqual(['Chrome (Linux)', 'Chrome (Linux)', support.phone]);
      await page.route('**/sync/push', (route) => route.abort());
      await page.getByRole('link', { name: 'Checklists' }).click();
      await page.getByRole('button', { name: 'New checklist' }).click();
      await page.getByRole('dialog').getByLabel('Title').fill('Only in memory');
      await page.keyboard.press('Enter');
      await expect(page.getByRole('heading', { name: 'Only in memory' })).toBeVisible();
      await page.waitForTimeout(1_000);
      await expect(remembering.getByText('Only in memory')).toHaveCount(0);
      const stored = await remembering.evaluate(async () => {
        const database = await new Promise<IDBDatabase>((resolve) => {
          const request = indexedDB.open('private-cloud');
          request.onsuccess = () => resolve(request.result);
        });
        const items = await new Promise((resolve) => {
          const request = database.transaction('items').objectStore('items').getAll();
          request.onsuccess = () => resolve(request.result);
        });
        database.close();
        return JSON.stringify(items);
      });
      expect(stored).not.toContain('Only in memory');

      // A sign-out always deletes all data of the User from the browser.
      await signOut(page);
      await page.getByRole('button', { name: 'Delete and sign out' }).click();
      for (const tab of [page, remembering]) await expectSignIn(tab);
      expect(await databases(page)).toEqual([]);
      await expect.poll(() => support.devices(page)).toEqual([support.phone]);
    });

    test('a sign-out that a tab learns too late still deletes everything there', async ({ page, context }) => {
      await support.addPasskey(page);
      await page.goto('account');
      await pressSignIn(page);
      const remembering = await context.newPage();
      await signInRemembered(remembering, 'checklists');
      await createChecklist(remembering, 'Signed out');
      await remembering.route('**/sync/push', (route) => route.abort());
      await add(remembering, 'Unsent');
      await expect(waiting(remembering)).toBeVisible();

      await page.evaluate(() => {
        const { postMessage } = BroadcastChannel.prototype;
        BroadcastChannel.prototype.postMessage = function (message) {
          Object.assign(window, { sendMessage: () => postMessage.call(this, message) });
        };
      });
      await signOut(page);
      await page.getByRole('button', { name: 'Delete and sign out' }).click();
      await expectSignIn(page);
      await expect.poll(() => databases(page)).toEqual([]);
      // The other tab looks before the message arrives, and takes it for a deletion by the browser.
      await remembering.evaluate(() => document.dispatchEvent(new Event('visibilitychange')));
      await expect(remembering.getByText('This tab still has changes')).toBeVisible();
      await page.evaluate(() => (window as any).sendMessage());
      await expect(remembering.getByText('This tab still has changes')).toHaveCount(0);
      await expect(remembering.getByRole('alert')).toHaveCount(0);
      await expectSignIn(remembering);
    });

    test('a storage that becomes full is named and loses nothing', async ({ page }) => {
      await signInRemembered(page, 'checklists');
      await createChecklist(page, 'Full');
      await add(page, 'Before');
      await expect(entries(page)).toHaveText(['Before']);
      await expect(synced(page)).toBeVisible();
      // Chromium asks for the real quota only every 30 seconds.
      await page.evaluate(() => {
        const { put } = IDBObjectStore.prototype;
        IDBObjectStore.prototype.put = () => {
          throw new DOMException('', 'QuotaExceededError');
        };
        Object.assign(window, { makeSpace: () => (IDBObjectStore.prototype.put = put) });
      });
      await add(page, 'Does not fit');
      await expect(page.locator('app-new-entry').getByRole('alert')).toContainText('The browser could not store this change.');
      await expect(newEntry(page)).toHaveValue('Does not fit');
      const before = page.getByRole('checkbox', { name: 'Before' });
      await before.click();
      await expect(page.getByRole('alert').first()).toContainText('The browser could not store this change.');
      await expect(before).not.toBeChecked();
      await page.getByRole('button', { name: 'Edit Before' }).click();
      await page.getByRole('dialog').getByLabel('Text').fill('After');
      await page.keyboard.press('Enter');
      await expect(page.getByRole('dialog').getByRole('alert')).toContainText('The browser could not store this change.');
      await page.evaluate(() => void (window as any).makeSpace());
      await page.keyboard.press('Enter');
      await expect(entries(page)).toHaveText(['After']);
      await page.getByRole('button', { name: 'Add' }).click();
      await expect(entries(page)).toHaveText(['After', 'Does not fit']);
      await expect(page.getByRole('alert')).toHaveCount(0);
      await expect(synced(page)).toBeVisible();
      expect(await entriesOf(page, 'Full')).toEqual(['After', 'Does not fit']);
    });

    /** The sign-in with the box fails and leaves no Session in the Core; without the box it works. */
    async function signInWithoutStorage(page: Page): Promise<void> {
      await support.addPasskey(page);
      await page.goto('account');
      await expect(page.getByRole('heading', { name: 'Sign in' })).toBeVisible();
      await expect(page.getByRole('alert')).toHaveCount(0);
      await box(page).check();
      await expect(async () => {
        await page.getByRole('button', { name: 'Sign in with passkey' }).click({ timeout: 2_000 });
        await expect(page.getByRole('alert')).toContainText('The browser could not use its storage.', { timeout: 2_000 });
      }).toPass({ timeout: 20_000 });
      await expect.poll(() => support.devices(page)).toEqual([support.phone]);
      await box(page).uncheck();
      await pressSignIn(page);
      await expect(page.getByRole('heading', { name: support.user })).toBeVisible();
    }

    test('a full storage is named, and the sign-in works without it', async ({ page, context }) => {
      const devTools = await context.newCDPSession(page);
      await devTools.send('Storage.overrideQuotaForOrigin', { origin: new URL(page.url()).origin, quotaSize: 1 });
      await signInWithoutStorage(page);
    });

    test('a browser that blocks the storage is named, and sign-in and sign-out work without it', async ({ playwright }, testInfo) => {
      const blockingProfile = await mkdtemp(join(tmpdir(), 'web-app-profile-'));
      await mkdir(join(blockingProfile, 'Default'));
      const BLOCKED = 2; // the setting "Don't allow sites to save data on your device"
      const preferences = { profile: { default_content_setting_values: { cookies: BLOCKED } } };
      await writeFile(join(blockingProfile, 'Default/Preferences'), JSON.stringify(preferences));
      // Only the full Chromium reads the preferences, not the small one that Playwright starts without a window.
      const { context, problems } = await support.openProfile(playwright, testInfo, blockingProfile, 'chromium');
      try {
        const page = await context.newPage();
        await page.goto('favicon.svg');
        const isBlocked = () => navigator.locks.request('test', () => false).catch(({ name }) => name === 'SecurityError');
        expect(await page.evaluate(isBlocked)).toBe(true);
        await signInWithoutStorage(page);
        await signOut(page);
        await expectSignIn(page);
        await expect.poll(() => support.devices(page)).toEqual([support.phone]);
        await expect(page.getByRole('alert')).toHaveCount(0);

        await pressSignIn(page);
        await page.route('**/sign-out', (route) => route.abort());
        await signOut(page);
        await expectSignIn(page);
        await expect(page.getByRole('alert')).toContainText('the Core did not confirm the sign-out');
        expect(problems).toEqual([]);
      } finally {
        await context.close();
        await rm(blockingProfile, { recursive: true, force: true });
      }
    });

    test('data that the browser deletes under an open tab goes out from its memory', async ({ page, context }) => {
      await signInRemembered(page, 'checklists');
      await createChecklist(page, 'Evicted');
      await context.setOffline(true);
      await add(page, 'Unsent');
      await expect(entries(page)).toHaveText(['Unsent']);
      await page.evaluate(
        () => new Promise((resolve) => (indexedDB.deleteDatabase('private-cloud').onsuccess = resolve)),
      );
      await add(page, 'Typed');
      await expectSignIn(page);
      await expect(page.getByRole('alert')).toContainText('is gone from the storage of this browser');
      await expect(page.getByText('This tab still has changes')).toBeVisible();
      expect(await databases(page)).toEqual([]);
      await context.setOffline(false);
      await box(page).check();
      await pressSignIn(page);
      await expect(entries(page)).toHaveText(['Unsent']);
      await expect(newEntry(page)).toHaveValue('Typed');
      await expect(synced(page)).toBeVisible();
      expect(await entriesOf(page, 'Evicted')).toEqual(['Unsent']);
      await signOut(page);
      await expectSignIn(page);
    });

    test('a new version applies at the next opening and keeps what is not sent', async ({ page, context }) => {
      test.setTimeout(60_000);
      await signInRemembered(page, 'checklists');
      await createChecklist(page, 'Update');
      await expectProgramFiles(page);
      await context.route('**/sync/push', (route) => route.abort());
      await add(page, 'Not sent yet');
      await expect(waiting(page)).toBeVisible();

      const folder = await mkdtemp(join(tmpdir(), 'web-app-version-'));
      try {
        const [startPage, manifest] = await page.evaluate(async () => {
          const file = async (name: string) => (await fetch(`/app/${name}?ngsw-bypass`)).text();
          return [await file('index.html'), await file('ngsw.json')] as const;
        });
        const newStartPage = startPage.replace('<head>', '<head><meta name="test-version" content="2">');
        const newManifest = JSON.parse(manifest);
        newManifest.hashTable['/app/index.html'] = createHash('sha1').update(newStartPage).digest('hex');
        await mkdir(join(folder, 'app'));
        await writeFile(join(folder, 'app/index.html'), newStartPage);
        await writeFile(join(folder, 'app/ngsw.json'), JSON.stringify(newManifest));
        execFileSync(process.env.PUBLISH!, [folder]);
      } finally {
        await rm(folder, { recursive: true, force: true });
      }

      const version = page.locator('meta[name=test-version]');
      await page.evaluate(() => Object.assign(window, { isSamePage: true }));
      // Another opening finds the new version in the background. It never touches a page in use.
      const next = await context.newPage();
      await expect(async () => {
        await next.goto('checklists');
        // The service worker looks for a new version when there were no requests for 5 seconds.
        await next.waitForTimeout(7_000);
        await expect(next.locator('meta[name=test-version]')).toHaveCount(1, { timeout: 100 });
      }).toPass();
      expect(await page.evaluate(() => 'isSamePage' in window)).toBe(true);
      await expect(version).toHaveCount(0);
      await add(page, 'With the old page');
      await expect(entries(page)).toHaveText(['Not sent yet', 'With the old page']);

      await page.reload();
      await expect(version).toHaveCount(1);
      await expect(entries(page)).toHaveText(['Not sent yet', 'With the old page']);
      await context.unroute('**/sync/push');
      await page.evaluate(() => document.dispatchEvent(new Event('visibilitychange')));
      await expect(synced(page)).toBeVisible();
      expect(await entriesOf(page, 'Update')).toEqual(['Not sent yet', 'With the old page']);
    });

    test('the Web App can be installed', async ({ page, context }) => {
      await page.goto('today');
      const devTools = await context.newCDPSession(page);
      const { errors, data } = await devTools.send('Page.getAppManifest');
      expect(errors).toEqual([]);
      const manifest = JSON.parse(data!);
      expect(manifest).toMatchObject({ id: '/app/', start_url: '/app/', scope: '/app/', display: 'standalone' });
      for (const { src, sizes } of manifest.icons) {
        const size = await page.evaluate(async (address) => {
          const { width, height } = await createImageBitmap(await (await fetch(address)).blob());
          return `${width}x${height}`;
        }, `/app/${src}`);
        expect(size).toBe(sizes);
      }
      // A private window can never install anything; that is the only thing that is missing.
      const { installabilityErrors } = await devTools.send('Page.getInstallabilityErrors');
      expect(installabilityErrors.map(({ errorId }) => errorId).filter((id) => id !== 'in-incognito')).toEqual([]);
    });
  });
}
