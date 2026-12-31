import { readFileSync } from 'node:fs';

import { chromium, type Browser } from '@playwright/test';
import ts from 'typescript';

import type { Step } from './device.ts';
import { coreAddress, coreState } from './node-device.ts';

const WEB_FOLDER = new URL('../', import.meta.url);
/** Below it the browser gets the files of web/ as JavaScript. */
const FILES_ADDRESS = `${coreAddress}/web-files/`;

let browser: Browser | undefined;

/** A tab with "Remember me": the same logic, with the Items in the database of a real browser. Each has its own profile. */
export async function createBrowserDevice(): Promise<{ perform(step: Step): Promise<unknown> }> {
  browser ??= await chromium.launch();
  const context = await browser.newContext();
  const page = await context.newPage();
  await page.route(`${FILES_ADDRESS}**`, (route) => {
    const source = readFileSync(new URL(route.request().url().slice(FILES_ADDRESS.length), WEB_FOLDER), 'utf8');
    const compilerOptions = { target: ts.ScriptTarget.ES2023, module: ts.ModuleKind.ESNext, verbatimModuleSyntax: true };
    return route.fulfill({ contentType: 'text/javascript', body: ts.transpileModule(source, { compilerOptions }).outputText });
  });
  await page.exposeFunction('signIn', (token: string) => coreState('sign-in', token));
  await page.goto(`${coreAddress}/status`); // any page of the Core
  const device = await page.evaluateHandle(async (address) => {
    const { WebDevice } = await import(`${address}two-devices-test/device.ts`);
    const { BrowserDatabase } = await import(`${address}src/logic/browser-database.ts`);
    const database = new BrowserDatabase();
    return WebDevice.create({
      coreAddress: '',
      signIn: (globalThis as any).signIn,
      storeOf: async (token: string) => {
        await database.start(token, { owner: undefined, items: [] });
        return database.itemsOf(token);
      },
      sessionEnded: (token: string) => database.endSession(token),
    });
  }, FILES_ADDRESS);
  return { perform: (step) => device.evaluate((device, step) => device.perform(step), step) };
}

export async function closeBrowser(): Promise<void> {
  await browser?.close();
}
