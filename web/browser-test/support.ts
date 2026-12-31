import { randomUUID } from 'node:crypto';

import { expect, type BrowserContext, type Page, type PlaywrightWorkerArgs, type TestInfo, type TestType } from '@playwright/test';

/** What web-app.spec.ts already has: one stack knows one Setup, so the tests of all areas run in that file. */
export interface Support {
  test: TestType<any, any>;
  user: string;
  /** The name of the device with which `askAsPhone` asks the Core. */
  phone: string;
  widths: { width: number; height: number }[];
  nothingStored: object;
  addPasskey(page: Page): Promise<void>;
  /** Signs in at the address. */
  signIn(page: Page, address?: string): Promise<void>;
  pressSignIn(page: Page): Promise<void>;
  expectSignIn(page: Page): Promise<void>;
  askAsPhone(page: Page, method: string, path: string, body?: object): Promise<any>;
  endOtherSessions(page: Page): Promise<void>;
  devices(page: Page): Promise<(string | null)[]>;
  expectUsable(page: Page): Promise<void>;
  storedData(page: Page): Promise<object>;
  openProfile(
    playwright: PlaywrightWorkerArgs['playwright'],
    testInfo: TestInfo,
    usedProfile?: string,
    channel?: string,
  ): Promise<{ context: BrowserContext; profile: string; problems: string[] }>;
  expectNoTrace(profile: string, texts: string[]): Promise<void>;
}

export interface Revision {
  id: string;
  itemId: string;
}

export const newEntry = (page: Page) => page.getByLabel('New entry');

/** Leaves the new Checklist open. */
export async function createChecklist(page: Page, title: string, entries: string[] = []): Promise<void> {
  await page.getByRole('button', { name: 'New checklist' }).click();
  await expect(page.getByRole('dialog').getByLabel('Title')).toBeFocused();
  await page.keyboard.type(title);
  await page.keyboard.press('Enter');
  await expect(page.getByRole('heading', { name: title, level: 1 })).toBeFocused();
  await newEntry(page).click();
  for (const entry of entries) {
    await page.keyboard.type(entry);
    await page.keyboard.press('Enter');
  }
  await expect(page.locator('app-checklist-detail ul.open li')).toHaveText(entries);
  await expect(newEntry(page)).toBeFocused();
  await expect(page.locator('app-checklist-detail').getByRole('img', { name: 'Synced', exact: true })).toBeVisible();
}

/** Another device of the User, without a user interface. */
export function phoneOf({ askAsPhone }: Support) {
  /** One Revision of a Checklist with the entries `entry-0`, `entry-1`, ...; `undefined` as text leaves one out. */
  async function push(
    page: Page,
    title: string,
    texts: (string | undefined)[],
    { base, ...changes }: { base?: Revision; parent_id?: null; encoding?: string; content?: string; deleted?: boolean } = {},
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
  async function checklists(page: Page) {
    const items: any[] = [];
    for (let since = 0, has_more = true; has_more; ) {
      const changes = await askAsPhone(page, 'GET', `/sync/changes?since=${since}`);
      items.push(...changes.items);
      ({ has_more, last_change: since } = changes);
    }
    return items.map(({ id, revision, conflicts }) => {
      const { title, entries = [] } = JSON.parse(revision.content);
      const texts: string[] = entries
        .toSorted((one: any, other: any) => one.position.value - other.position.value)
        .map((entry: any) => (entry.checked.value ? `✓ ${entry.text}` : entry.text));
      return { id, title, texts, deleted: revision.deleted, conflicts: conflicts.length };
    });
  }

  /** The entries of a Checklist that is not deleted, in the order of their positions. */
  async function entriesOf(page: Page, title: string): Promise<string[] | undefined> {
    return (await checklists(page)).find((checklist) => checklist.title === title && !checklist.deleted)?.texts;
  }

  return { push, checklists, entriesOf };
}
