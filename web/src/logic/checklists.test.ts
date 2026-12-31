import assert from 'node:assert/strict';
import { beforeEach, mock, test } from 'node:test';

import type { Conflict } from '../api/generated/index.ts';
import type { ChecklistConflict } from './checklist-conflict.ts';
import { Checklists, checklistsIn } from './checklists.ts';
import { MemoryItemStore, type LocalItem } from './item-store.ts';
import { LocalItems } from './local-items.ts';

// Everything here happens without a network, as in ChecklistsTest of the Android App.
const TOKEN = 'token';
const USER = { id: 'u-1', name: 'Alex' };
const RECEIVED_ID = 'i-1';

let items: LocalItems;
let checklists: Checklists;
let changeCount: number;

mock.timers.enable({ apis: ['Date'] });

beforeEach(async () => {
  mock.timers.setTime(1_000);
  changeCount = 0;
  items = new LocalItems(new MemoryItemStore());
  checklists = new Checklists(items, () => changeCount++);
  await items.claim(USER, TOKEN, undefined);
});

const all = async () => checklistsIn((await items.read()).items);
const checklist = async (id: string) => (await all()).find((checklist) => checklist.id === id)!;
const entries = async (id: string) => (await checklist(id)).entries.map(({ text, isChecked }) => (isChecked ? `[${text}]` : text));
const entryId = async (id: string, text: string) => (await checklist(id)).entries.find((entry) => entry.text === text)!.id;
const item = async (id: string): Promise<LocalItem> => (await items.read()).items.find((item) => item.id === id)!;
const content = async (id: string) => (await item(id)).content;

async function create(...texts: string[]): Promise<string> {
  const id = (await checklists.create('Trip'))!;
  for (const text of texts) await checklists.addEntries(id, [text]);
  return id;
}

/** A Checklist that came from another device or another version of the Superapp. */
async function received(content: string, encoding = 'json', conflicts: Conflict[] = []): Promise<string> {
  const created_at = '2026-12-01T10:00:00Z';
  await items.storeChanges(TOKEN, {
    data_state: 'd-1',
    reload_required: false,
    has_more: false,
    last_change: 1,
    items: [
      {
        id: RECEIVED_ID,
        module: 'checklists',
        item_type: 'checklist',
        revision: { id: 'r-1', parent_id: null, merged_parent_id: null, encoding, content, deleted: false, created_at },
        conflicts,
      },
    ],
  });
  return RECEIVED_ID;
}

const conflict = (id: string, entry_id: string | null, field: string | null, content: string | null): Conflict => ({
  entry_id,
  field,
  versions: [{ id, encoding: 'json', content, created_at: '2026-12-01T10:00:00Z' }],
});

test('create, check, rename and delete', async () => {
  const id = await create('Passport', ' Socks ');
  await checklists.setChecked(id, await entryId(id, 'Socks'), true);
  assert.equal(await checklists.rename(id, 'Trip', 'Trip to Rome'), 'saved');
  assert.equal(await checklists.changeText(id, await entryId(id, 'Passport'), 'Passport', 'ID card'), 'saved');

  assert.equal((await checklist(id)).title, 'Trip to Rome');
  assert.deepEqual(await entries(id), ['ID card', '[Socks]']);
  assert.equal((await checklist(id)).isWaiting, true);
  assert.equal((await item(id)).queue.length, 1, 'changes without a network are one Revision');

  await checklists.deleteEntry(id, await entryId(id, 'Socks'));
  assert.deepEqual(await entries(id), ['ID card']);
  await checklists.delete(id, []);
  assert.deepEqual(await all(), []);
  assert.equal((await item(id)).queue.length, 1, 'the Core learns of the deletion');
});

test('checking an entry keeps its place', async () => {
  const id = await create('a', 'b');
  await checklists.setChecked(id, await entryId(id, 'a'), true);
  assert.deepEqual(await entries(id), ['[a]', 'b']);
});

test('the Checklist edited last comes first', async () => {
  const first = await create();
  mock.timers.setTime(2_000);
  const second = await create();
  assert.deepEqual((await all()).map(({ id }) => id), [second, first]);
  mock.timers.setTime(3_000);
  await checklists.addEntries(first, ['Passport']);
  assert.deepEqual((await all()).map(({ id }) => id), [first, second]);
});

test('moving changes only the moved entry', async () => {
  const id = await create('a', 'b', 'c');
  const stored = async (text: string) => JSON.parse(await content(id)).entries.find((entry: { text: string }) => entry.text === text);
  const before = [await stored('a'), await stored('b')];
  await checklists.move(id, await entryId(id, 'c'), -1);
  assert.deepEqual(await entries(id), ['a', 'c', 'b']);
  assert.deepEqual([await stored('a'), await stored('b')], before);

  await checklists.move(id, await entryId(id, 'a'), 1);
  assert.deepEqual(await entries(id), ['c', 'a', 'b']);
  await checklists.move(id, await entryId(id, 'b'), 1);
  await checklists.move(id, await entryId(id, 'c'), -1);
  assert.deepEqual(await entries(id), ['c', 'a', 'b'], 'the ends stay the ends');
});

// Halving the distance has an end, and two devices can give two entries the same position.
test('moving works without a number between two entries', async () => {
  const position = { value: 1, changed_at: 1 };
  const id = await received(JSON.stringify({ title: 'T', entries: ['c', 'b', 'a'].map((id) => ({ id, text: id, position })) }));
  await checklists.move(id, 'c', -1);
  assert.deepEqual(await entries(id), ['a', 'c', 'b']);
  for (let count = 0; count < 200; count++) {
    const [first, second, last] = await entries(id);
    await checklists.move(id, last!, -1);
    assert.deepEqual(await entries(id), [first, last, second]);
  }
});

test('resetting changes every check mark at the same time', async () => {
  const id = await create('a', 'b');
  mock.timers.setTime(5_000);
  await checklists.setChecked(id, await entryId(id, 'a'), true);
  mock.timers.setTime(9_000);
  await checklists.resetChecks(id);
  assert.deepEqual(await entries(id), ['a', 'b']);
  assert.equal((await content(id)).match(/"checked":\{"value":false,"changed_at":9000\}/g)?.length, 2);
});

test('a change is later than the one that the User saw, although the clock of this device is behind', async () => {
  const id = await received('{"title":"T","entries":[{"id":"a","text":"a","checked":{"value":true,"changed_at":7000}}]}');
  await checklists.setChecked(id, 'a', false);
  assert.match(await content(id), /"checked":\{"value":false,"changed_at":7001\}/);
});

test('every change keeps the fields of a newer version and the digits of their numbers', async () => {
  const stored = (title: string, entry: string) =>
    `{"title":"${title}","color":{"x":1.50},"__proto__":{"y":1e2},"entries":[{"id":"a",${entry},` +
    '"position":{"value":1.0,"changed_at":1},"due":9007199254740993}]}';
  const id = await received(stored('T', '"text":"a","checked":{"value":true,"changed_at":1,"by":"x"}'));
  await checklists.rename(id, 'T', 'U');
  await checklists.changeText(id, 'a', 'a', 'b');
  await checklists.setChecked(id, 'a', false);
  assert.equal(await content(id), stored('U', '"text":"b","checked":{"value":false,"changed_at":1000,"by":"x"}'));

  await checklists.addEntries(id, ['c']);
  await checklists.move(id, 'a', 1);
  await checklists.resetChecks(id);
  await checklists.deleteEntry(id, await entryId(id, 'c'));
  assert.equal(
    await content(id),
    stored('U', '"text":"b","checked":{"value":false,"changed_at":1001,"by":"x"}').replace('"value":1.0,"changed_at":1}', '"value":3,"changed_at":1000}'),
  );
});

test('an unreadable Checklist never changes, but the User can delete it', async () => {
  for (const [unreadable, encoding] of [
    ['AAEC', 'sealed/9'],
    ['{"title":"T","entries":[]}', 'json/2'],
    ['{', 'json'],
    ['['.repeat(200_000), 'json'],
    ['{"title":"T"}', 'json'],
    ['{"title":"T","entries":[{"id":"a"},{"id":"a"}]}', 'json'],
    ['{"title":"T","entries":[{"id":7}]}', 'json'],
  ] as const) {
    await items.deleteAll();
    await items.claim(USER, TOKEN, undefined);
    const id = await received(unreadable, encoding, [conflict('v-1', 'a', 'text', '"x"')]);
    assert.equal((await checklist(id)).isReadable, false, unreadable.slice(0, 50));
    assert.deepEqual((await checklist(id)).conflicts, [{ kind: 'unreadable', entryId: null, versionIds: ['v-1'] }]);
    assert.equal(await checklists.addEntries(id, ['a']), 'changedMeanwhile');
    assert.equal(await checklists.rename(id, '', 'U'), 'changedMeanwhile');
    assert.equal(await content(id), unreadable);
    assert.equal((await item(id)).queue.length, 0);
    await checklists.delete(id, []);
    assert.deepEqual(await all(), []);
    assert.equal((await item(id)).queue[0]!.content, unreadable);
  }
});

test('a text that the Sync changed meanwhile is not overwritten', async () => {
  const id = await create('Passport');
  const passport = await entryId(id, 'Passport');
  await checklists.changeText(id, passport, 'Passport', 'from the Sync');
  assert.equal(await checklists.changeText(id, passport, 'Passport', 'typed'), 'changedMeanwhile');
  assert.equal(await checklists.rename(id, 'Old', 'typed'), 'changedMeanwhile');
  assert.deepEqual(await entries(id), ['from the Sync']);

  await checklists.deleteEntry(id, passport);
  assert.equal(await checklists.changeText(id, passport, 'from the Sync', 'typed'), 'saved');
  assert.deepEqual(await entries(id), ['typed'], 'the text survives the deleted entry');
});

test('a Checklist cannot grow over the limit of the Core', async () => {
  const id = await create('a');
  const before = await content(id);
  const tooLong = 'ü'.repeat(128 * 1024);
  assert.equal(await checklists.addEntries(id, ['b', tooLong]), 'tooLarge');
  assert.equal(await content(id), before);
  assert.equal(await checklists.create(tooLong), undefined);
});

test('only a change asks for a Sync', async () => {
  const id = await create('a');
  const before = changeCount;
  await checklists.changeText(id, await entryId(id, 'a'), 'other', 'b');
  assert.equal(changeCount, before);
  await checklists.setChecked(id, await entryId(id, 'a'), true);
  assert.equal(changeCount, before + 1);
});

// --- Conflicts ---

const TRIP = '{"title":"Trip","entries":[{"id":"a","text":"Socks"},{"id":"b","text":"Book"}]}';
const receivedTrip = (...conflicts: Conflict[]) => received(TRIP, 'json', conflicts);
const resolved = async (id: string) => (await item(id)).queue.flatMap(({ resolves }) => resolves);

/** The only one, or that at the entry. */
async function open<Kind extends ChecklistConflict['kind']>(id: string, kind: Kind, entryId?: string | null) {
  const { conflicts } = await checklist(id);
  const found = entryId === undefined ? conflicts : conflicts.filter((conflict) => conflict.entryId === entryId);
  assert.deepEqual(found.map((conflict) => conflict.kind), [kind]);
  return found[0] as Extract<ChecklistConflict, { kind: Kind }>;
}

test('the User chooses a text, and the rest stays open', async () => {
  const id = await receivedTrip(conflict('v-1', 'a', 'text', '"Boots"'), conflict('v-2', null, 'title', '"Rome"'));
  const title = { kind: 'texts', entryId: null, versionIds: ['v-2'], shown: 'Trip', others: [{ id: 'v-2', text: 'Rome' }] };
  const text = { kind: 'texts', entryId: 'a', versionIds: ['v-1'], shown: 'Socks', others: [{ id: 'v-1', text: 'Boots' }] };
  assert.deepEqual((await checklist(id)).conflicts, [title, text]);

  await checklists.setChecked(id, 'a', true);
  assert.equal((await checklist(id)).conflicts.length, 2, 'a check mark decides nothing');
  assert.equal(await checklists.chooseText(id, await open(id, 'texts', null), 'Rome'), 'saved');
  assert.equal((await checklist(id)).title, 'Rome');
  assert.deepEqual((await checklist(id)).conflicts, [text]);

  assert.equal(await checklists.chooseText(id, await open(id, 'texts'), 'Socks'), 'saved');
  assert.deepEqual(await entries(id), ['[Socks]', 'Book']);
  assert.deepEqual((await checklist(id)).conflicts, []);
  assert.equal((await item(id)).queue.length, 1);
  assert.deepEqual(await resolved(id), ['v-2', 'v-1'], 'one Revision carries both decisions');
});

test('keeping the shown text also reaches the Core', async () => {
  const id = await receivedTrip(conflict('v-1', 'a', 'text', '"Boots"'));
  await checklists.chooseText(id, await open(id, 'texts'), 'Socks');
  assert.deepEqual(await resolved(id), ['v-1']);
  assert.equal(changeCount, 1);
});

test('all texts of an entry stay as entries below each other', async () => {
  const boots = conflict('v-1', 'a', 'text', '"Boots"');
  const id = await receivedTrip({ ...boots, versions: [...boots.versions, ...conflict('v-2', 'a', 'text', '"Hat"').versions] });
  assert.equal(await checklists.keepAllTexts(id, await open(id, 'texts')), 'saved');
  assert.deepEqual(await entries(id), ['Socks', 'Boots', 'Hat', 'Book']);
  assert.deepEqual(await resolved(id), ['v-1', 'v-2']);
});

test('an entry that another device deleted stays or goes', async () => {
  const id = await receivedTrip(conflict('v-a', 'a', null, null), conflict('v-b', 'b', null, null));
  assert.equal(await checklists.keep(id, await open(id, 'deletion', 'a')), 'saved');
  assert.equal(await checklists.deleteEntry(id, 'b', await open(id, 'deletion', 'b')), 'saved');
  assert.deepEqual(await entries(id), ['Socks']);
  assert.deepEqual((await checklist(id)).conflicts, []);
  assert.deepEqual(await resolved(id), ['v-a', 'v-b']);
});

test('the texts of an entry come before its deletion', async () => {
  const id = await receivedTrip(conflict('v-1', 'a', null, null), conflict('v-2', 'a', 'text', '"Boots"'));
  assert.deepEqual((await checklist(id)).conflicts.map(({ versionIds }) => versionIds), [['v-2'], ['v-1']]);
});

test('deleting a Checklist decides every Conflict that the User saw', async () => {
  const id = await receivedTrip(
    conflict('v-1', null, null, null), conflict('v-2', 'a', 'text', '"Boots"'), conflict('v-3', 'b', 'text', '"Map"'),
  );
  await checklists.delete(id, (await checklist(id)).conflicts.slice(0, 2));
  assert.deepEqual(await resolved(id), ['v-1', 'v-2']);
  assert.deepEqual((await item(id)).conflicts.flatMap(({ versions }) => versions.map((version) => version.id)), ['v-3']);
});

test('the User chooses the content of a Checklist that the Core could not merge', async () => {
  const other = '{"title":"Rome","entries":[{"id":"c","text":"Map"}],"color":1.0}';
  // The other device deleted it, and the Core has that in the same place.
  const place = conflict('v-1', null, null, other);
  const id = await receivedTrip({ ...place, versions: [...place.versions, ...conflict('v-2', null, null, null).versions] });
  assert.deepEqual((await checklist(id)).conflicts.map(({ kind }) => kind), ['contents', 'deletion']);
  const contents = (await checklist(id)).conflicts[0] as Extract<ChecklistConflict, { kind: 'contents' }>;
  assert.deepEqual([contents.shown, ...contents.others].map(({ title }) => title), ['Trip', 'Rome']);
  assert.equal(await checklists.chooseContent(id, contents, 'v-1'), 'saved');
  assert.equal(await content(id), other);
  assert.deepEqual(await resolved(id), ['v-1']);
});

test('keeping the shown content changes nothing in it', async () => {
  const id = await receivedTrip(conflict('v-1', null, null, '{"title":"Rome","entries":[]}'));
  assert.equal(await checklists.chooseContent(id, await open(id, 'contents'), null), 'saved');
  assert.equal(await content(id), TRIP);
  assert.deepEqual(await resolved(id), ['v-1']);
});

test('a text that another device changed is not deleted unseen', async () => {
  const id = await receivedTrip(conflict('v-1', 'a', null, null));
  const seen = await open(id, 'deletion');
  await checklists.changeText(id, 'a', 'Socks', 'Wool socks');
  assert.equal(await checklists.deleteEntry(id, 'a', seen), 'changedMeanwhile');
  assert.deepEqual(await entries(id), ['Wool socks', 'Book']);
});

test('versions of a newer Web App are marked and stay', async () => {
  const id = await receivedTrip(
    conflict('v-1', 'a', 'due', '7'), conflict('v-2', null, null, '{}'), conflict('v-3', 'b', 'text', '['.repeat(200_000)),
    conflict('v-4', 'b', 'text', null), conflict('v-5', 'gone', null, null),
  );
  assert.deepEqual((await checklist(id)).conflicts, [
    { kind: 'unreadable', entryId: null, versionIds: ['v-2'] },
    { kind: 'unreadable', entryId: 'a', versionIds: ['v-1'] },
    { kind: 'unreadable', entryId: 'b', versionIds: ['v-3'] },
    { kind: 'unreadable', entryId: 'b', versionIds: ['v-4'] },
  ]);
});

test('an unreadable Checklist that another device deleted can stay as it is', async () => {
  const id = await received('{"new":1}', 'json/2', [conflict('v-1', null, null, null)]);
  assert.equal(await checklists.keep(id, await open(id, 'deletion')), 'saved');
  assert.equal(await content(id), '{"new":1}');
  assert.deepEqual(await resolved(id), ['v-1']);
});

test('a decision on something that changed meanwhile is not saved', async () => {
  const place = conflict('v-1', 'a', 'text', '"Boots"');
  const id = await receivedTrip(place);
  const seen = await open(id, 'texts');
  await receivedTrip({ ...place, versions: [...place.versions, ...conflict('v-2', 'a', 'text', '"Hat"').versions] });
  assert.equal(await checklists.chooseText(id, seen, 'Boots'), 'changedMeanwhile');
  assert.equal(await checklists.keepAllTexts(id, seen), 'changedMeanwhile');
  assert.deepEqual(await entries(id), ['Socks', 'Book']);
  assert.equal((await item(id)).queue.length, 0);
  assert.equal(changeCount, 0);
  assert.deepEqual((await open(id, 'texts')).versionIds, ['v-1', 'v-2']);
});

test('a step that fails changes nothing, and the next one works', async () => {
  const store = new MemoryItemStore();
  const failing = store.transaction(async (rows) => {
    await rows.putItem({ id: 'x' } as LocalItem);
    throw new Error('stopped');
  });
  await assert.rejects(failing, /stopped/);
  assert.deepEqual(await store.transaction((rows) => rows.items()), []);
});

// --- User ---

test('another User never gets the Items of the previous one', async () => {
  await create();
  assert.deepEqual(await items.claim({ id: 'u-2', name: 'Robin' }, 'other', 'd-1'), { count: 1, successor: undefined });
  assert.equal((await items.read()).owner?.token, TOKEN);
  assert.equal(await items.owner('other'), undefined);
  assert.equal((await all()).length, 1);

  await items.deleteAll(); // the User agreed
  assert.equal(await items.claim({ id: 'u-2', name: 'Robin' }, 'other', undefined), undefined);
  assert.deepEqual(await all(), []);
});

test('without waiting changes another User simply replaces the previous one', async () => {
  await received('{"title":"Trip","entries":[]}');
  assert.equal(await items.claim({ id: 'u-2', name: 'Robin' }, 'other', 'd-1'), undefined);
  assert.deepEqual(await all(), []);
});

test('after a Setup of the Core from scratch the same person takes over the Items', async () => {
  const id = await received('{"title":"Trip","entries":[]}');
  const question = await items.claim({ ...USER, id: 'u-2' }, 'new', 'd-2');
  assert.equal(question?.count, 1);
  await items.takeOver(question!.successor!);
  assert.equal((await items.owner('new'))?.userId, 'u-2');
  assert.deepEqual((await item(id)).queue.map((revision) => [revision.id, revision.isSending]), [['r-1', true]]);
});

test('after a restore the Items of the same User wait before anybody can sign out', async () => {
  const id = await received('{"title":"Trip","entries":[]}');
  await items.claim(USER, 'new', 'd-2');
  assert.equal((await checklist(id)).isWaiting, true);
  assert.equal((await items.owner('new'))?.lastChange, 0);
});
