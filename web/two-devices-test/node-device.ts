import { execFileSync } from 'node:child_process';

import { MemoryItemStore } from '../src/logic/item-store.ts';
import { WebDevice } from './device.ts';

const { TEST_CORE_URL, TEST_CORE_STATE_SCRIPT } = process.env;
if (!TEST_CORE_URL || !TEST_CORE_STATE_SCRIPT) throw new Error('run android/scripts/two-devices-test.sh');
export const coreAddress = TEST_CORE_URL;

export function coreState(...command: string[]): void {
  execFileSync(TEST_CORE_STATE_SCRIPT!, command, { stdio: ['ignore', 'ignore', 'inherit'] });
}

/** A tab without "Remember me": the Items are in the memory. */
export function createNodeDevice(): Promise<WebDevice> {
  const store = new MemoryItemStore();
  return WebDevice.create({
    coreAddress,
    signIn: async (token) => coreState('sign-in', token),
    storeOf: async () => store,
    sessionEnded: async () => {},
  });
}
