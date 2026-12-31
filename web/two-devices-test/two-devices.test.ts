import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { after, test } from 'node:test';
import { setTimeout as sleep } from 'node:timers/promises';

import { closeBrowser, createBrowserDevice } from './browser-device.ts';
import type { Step } from './device.ts';
import { coreState, createNodeDevice } from './node-device.ts';

// android/scripts/two-devices-test.sh starts the Core. The scenarios share the User, so each looks only at its Checklists.
interface Scenario {
  name: string;
  entries: string[];
  steps: (Step & { device?: 'phone' | 'tablet' })[];
  expected: Record<string, unknown>;
}
const { scenarios }: { scenarios: Scenario[] } = JSON.parse(
  readFileSync(new URL('../../vertrag/two-devices.json', import.meta.url), 'utf8'),
);

/** The order in which the Core received the versions of a Conflict says nothing. */
const sorted = (state: any) =>
  state && {
    ...state,
    conflicts: state.conflicts.map((conflict: { versions: unknown[] }) => ({
      ...conflict,
      versions: conflict.versions.map((version) => JSON.stringify(version)).sort(),
    })),
  };

/** One without and one with "Remember me": Items in the memory and in the database of the browser. */
const KINDS = [
  { store: 'memory', createDevice: createNodeDevice },
  { store: 'database', createDevice: createBrowserDevice },
];
after(closeBrowser);

/** Returns whether a request was interrupted. */
async function run(
  scenario: Scenario,
  createDevice: (typeof KINDS)[number]['createDevice'],
  interruption: Pick<Step, 'request' | 'phase'>,
): Promise<boolean> {
  const devices = { phone: await createDevice(), tablet: await createDevice() };
  const { phone, tablet } = devices;
  const ids: Record<string, string> = {};
  let wasInterrupted = false;
  const perform = async ({ device, checklist, ...step }: Scenario['steps'][number]): Promise<void> => {
    await sleep(2); // a later step has a later time
    if (step.action === 'save_core') return coreState('save');
    if (step.action === 'restore_core') return coreState('restore');
    if (step.action === 'check_core_passed') return coreState('check-passed');
    if (step.action === 'create') {
      ids[checklist!] = (await devices[device!].perform({ ...step, text: checklist! })) as string;
      return;
    }
    const isInterrupted = step.action === 'interrupted_sync';
    const answer = await devices[device!].perform({
      ...step,
      ...(checklist === undefined ? {} : { checklist: ids[checklist]! }),
      ...(isInterrupted ? interruption : {}),
    });
    if (isInterrupted) wasInterrupted = answer as boolean;
  };

  await phone.perform({ action: 'sync' });
  await perform({ device: 'phone', action: 'create', checklist: 'Trip' });
  for (const text of scenario.entries) await perform({ device: 'phone', action: 'add', checklist: 'Trip', text });
  await phone.perform({ action: 'sync' });
  await tablet.perform({ action: 'sync' });
  for (const step of scenario.steps) await perform(step);
  // The phone learns only at the end what the Core merged after the tablet sent its changes.
  for (const device of [phone, tablet, phone]) await device.perform({ action: 'sync' });

  for (const [name, expected] of Object.entries(scenario.expected)) {
    for (const device of [phone, tablet]) {
      assert.deepEqual(sorted(await device.perform({ action: 'state', checklist: ids[name]! })), sorted(expected), name);
    }
    const question = { action: 'content', checklist: ids[name]! };
    if (expected !== null) assert.equal(await phone.perform(question), await tablet.perform(question));
  }
  const counts = (await phone.perform({ action: 'counts' })) as { waiting: number };
  assert.deepEqual(await tablet.perform({ action: 'counts' }), counts, 'nothing is there twice');
  assert.equal(counts.waiting, 0);
  return wasInterrupted;
}

for (const { store, createDevice } of KINDS) {
  for (const scenario of scenarios) {
    test(`${scenario.name} (${store})`, async () => {
      for (const phase of ['before_the_core', 'after_the_core'] as const) {
        let request = 0;
        while (await run(scenario, createDevice, { request, phase })) request++;
        if (!scenario.steps.some(({ action }) => action === 'interrupted_sync')) return;
        assert.ok(request > 1, 'push and fetch were both interrupted');
      }
    });
  }
}

test('many and large Checklists go out in several requests and come in pages', async () => {
  const phone = await createNodeDevice();
  await phone.perform({ action: 'sync' });
  for (let count = 0; count < 3; count++) {
    const id = (await phone.checklists.create('large'))!;
    await phone.checklists.addEntry(id, 'ü'.repeat(100 * 1024));
  }
  for (let count = 0; count < 150; count++) await phone.checklists.create('small');
  await phone.perform({ action: 'sync' });

  const tablet = await createNodeDevice();
  await tablet.perform({ action: 'sync' });
  assert.deepEqual(await tablet.perform({ action: 'counts' }), await phone.perform({ action: 'counts' }));
});

test('a rejected change stays and takes up later ones, and the others go out', async () => {
  const phone = await createNodeDevice();
  await phone.perform({ action: 'sync' });
  const rejectedId = (await phone.items.create('Not a Module', 'checklist', 'json', '1'))!;
  const id = (await phone.checklists.create('Trip'))!;
  assert.deepEqual(await phone.run(), { kind: 'failed', failure: { kind: 'changeRejected' } });

  assert.equal((await phone.checklist(id))?.isWaiting, false);
  await phone.items.update(rejectedId, (item) => ({ ...item, content: '2' }));
  const { queue } = (await phone.items.read()).items.find((item) => item.id === rejectedId)!;
  assert.deepEqual(queue.map(({ content, isSending }) => [content, isSending]), [['2', false]]);
});

test('a change during the Sync is neither lost nor overwritten', async () => {
  const [phone, tablet] = [await createNodeDevice(), await createNodeDevice()];
  await phone.perform({ action: 'sync' });
  const id = (await phone.checklists.create('Trip'))!;
  const running = phone.run();
  const texts = Array.from({ length: 30 }, (_, number) => `${number}`);
  for (const text of texts) {
    await phone.checklists.addEntry(id, text);
    await sleep(1);
  }
  await running;
  await phone.perform({ action: 'sync' });
  await tablet.perform({ action: 'sync' });
  assert.deepEqual((await tablet.checklist(id))?.entries.map(({ text }) => text), texts);
});

test('two Syncs at the same time send a change once', async () => {
  const phone = await createNodeDevice();
  await phone.perform({ action: 'sync' });
  const id = (await phone.checklists.create('Trip'))!;
  const results = await Promise.all([phone.run(), phone.run()]);
  assert.deepEqual(results.map(({ kind }) => kind), ['done', 'done']);
  assert.deepEqual((await phone.checklist(id))?.conflicts, []);
});
