import { execFileSync } from 'node:child_process';
import { mkdtemp, readFile, readdir, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

import { expect, test as base, type BrowserContext, type Page, type PlaywrightWorkerArgs, type TestInfo } from '@playwright/test';

import { createAndroidPasskey } from './android-passkey.ts';
import { testChecklists } from './checklists.ts';
import { testConflicts } from './conflicts.ts';
import { testRememberMe } from './remember-me.ts';

const USER = 'Ada Lovelace';
const PHONE = 'Phone of Ada';
const WIDTHS = [
  { layout: 'bar', width: 360, height: 640 },
  { layout: 'rail', width: 800, height: 900 },
  { layout: 'side navigation', width: 1280, height: 800 },
];

let passkey: ReturnType<typeof createAndroidPasskey>;
/** The Session of the Android App. The tests ask the Core with it. */
let phoneToken: string;
/** Unlike a password manager, Chromium counts the uses, and the Core rejects a count that it has already seen. */
let signCount = 0;

/** Fails if a page breaks its CSP or Trusted Types, throws, or loads something from a foreign server. */
const test = base.extend<{ watched: void }>({
  watched: [
    async ({ context }, use) => {
      const problems = watch(context);
      await use();
      expect(problems).toEqual([]);
    },
    { auto: true },
  ],
});

function watch(context: BrowserContext): string[] {
  const problems: string[] = [];
  context.on('weberror', (error) => problems.push(error.error().message));
  context.on('console', (message) => {
    // Chromium also reports every answer with an error status; the Web App expects those.
    if (message.type() === 'error' && !message.text().startsWith('Failed to load resource')) problems.push(message.text());
  });
  context.on('request', (request) => {
    if (new URL(request.url()).host !== process.env.DOMAIN) problems.push(`request to ${request.url()}`);
  });
  return problems;
}

/** Asks the Core as the Android App does. Waits if the limit of nginx is reached. */
async function askCore(page: Page, method: string, path: string, body?: object, token?: string) {
  let status = 0;
  let answer: any;
  await expect(async () => {
    [status, answer] = await page.evaluate(
      async ([method, path, body, token]) => {
        const headers: Record<string, string> = body ? { 'Content-Type': 'application/json' } : {};
        if (token) headers['Authorization'] = `Bearer ${token}`;
        const response = await fetch(path!, { method: method!, headers, ...(body ? { body } : {}), cache: 'no-store' });
        const text = await response.text();
        return [response.status, response.headers.get('Content-Type')?.includes('json') ? JSON.parse(text) : text] as const;
      },
      [method, path, body && JSON.stringify(body), token],
    );
    expect(status).not.toBe(429);
  }).toPass();
  expect(status, `${method} ${path}`).toBeLessThan(300);
  return answer;
}

/** Each test starts with the phone as the only device: Playwright closes a window without telling the page. */
test.beforeEach(async ({ page }) => {
  await page.goto('favicon.svg');
  await endOtherSessions(page);
});

/** The phone signs out all other devices. */
async function endOtherSessions(page: Page): Promise<void> {
  for (const session of await askCore(page, 'GET', '/sessions', undefined, phoneToken)) {
    if (!session.is_current) await askCore(page, 'DELETE', `/sessions/${session.id}`, undefined, phoneToken);
  }
}

async function devices(browserPage: Page): Promise<(string | null)[]> {
  // A page of its own, so that nothing happens on the page under test.
  const page = await browserPage.context().newPage();
  await page.goto('favicon.svg');
  const sessions = await askCore(page, 'GET', '/sessions', undefined, phoneToken);
  await page.close();
  return sessions.map((session: { device_name: string | null }) => session.device_name).sort();
}

/** A device that creates and keeps passkeys. */
async function addAuthenticator(page: Page) {
  const devTools = await page.context().newCDPSession(page);
  await devTools.send('WebAuthn.enable');
  const { authenticatorId } = await devTools.send('WebAuthn.addVirtualAuthenticator', {
    options: {
      protocol: 'ctap2',
      transport: 'internal',
      hasResidentKey: true,
      hasUserVerification: true,
      isUserVerified: true,
    },
  });
  return { devTools, authenticatorId };
}

async function addPasskey(page: Page): Promise<void> {
  const { devTools, authenticatorId } = await addAuthenticator(page);
  signCount += 100; // more than one test signs in
  await devTools.send('WebAuthn.addCredential', { authenticatorId, credential: { ...passkey.credential, signCount } });
}

async function signIn(page: Page, address = 'account'): Promise<void> {
  await addPasskey(page);
  await page.goto(address);
  await pressSignIn(page);
}

async function pressSignIn(page: Page): Promise<void> {
  await expect(async () => {
    const button = page.getByRole('button', { name: /^(Sign in with passkey|Mit Passkey anmelden)$/ });
    if (await button.isVisible()) await button.click();
    await expect(page.getByRole('link', { name: /^(Account|Konto)$/ })).toBeVisible({ timeout: 2_000 });
  }).toPass();
}

async function expectSignIn(page: Page): Promise<void> {
  await expect(page.getByRole('heading', { name: 'Sign in', level: 1 })).toBeVisible();
  await expect(page.getByText(USER)).toHaveCount(0);
}

/** Everything that this browser keeps for the Web App beyond the tab. */
async function storedData(page: Page) {
  return page.evaluate(async () => ({
    localStorage: Object.keys(localStorage),
    sessionStorage: Object.keys(sessionStorage),
    databases: (await indexedDB.databases()).map(({ name }) => name),
    caches: await caches.keys(),
    cookies: document.cookie,
    serviceWorkers: (await navigator.serviceWorker.getRegistrations()).length,
    windowName: window.name,
  }));
}

const NOTHING = {
  localStorage: [],
  sessionStorage: [],
  databases: [],
  caches: [],
  cookies: '',
  serviceWorkers: 0,
  windowName: '',
};

// The Setup works only once, and every test counts the devices.
test.describe.configure({ mode: 'serial' });

test.beforeAll('Setup in the browser, then the phone replaces the passkey', async ({ browser }, testInfo) => {
  testInfo.setTimeout(90_000);
  const { baseURL, locale } = testInfo.project.use;
  const page = await browser.newPage({ baseURL: baseURL!, locale: locale! });
  const problems = watch(page.context());
  await setUpInBrowser(page);
  await replacePasskeyOnPhone(page);

  // The Session and the passkey of the Setup have ended.
  await page.getByRole('link', { name: 'Account' }).click();
  await expect(page.getByRole('alert')).toContainText('Your Session is no longer valid');
  await page.getByRole('button', { name: 'Sign in with passkey' }).click();
  await expect(page.getByRole('alert')).toContainText('The Core did not accept the passkey');
  expect(problems).toEqual([]);
  await page.close();
});

async function setUpInBrowser(page: Page): Promise<void> {
  const code = process.env.SETUP_CODE!;
  await addAuthenticator(page);
  await page.route('**/status', (route) => route.abort());
  await page.goto('checklists');
  await expect(page.getByRole('heading', { name: 'The Core is not ready' })).toBeFocused();
  await expect(page.getByRole('alert')).toHaveText('The Core is not reachable. Please check the connection.');
  await expectUsable(page);
  await page.unroute('**/status');
  await page.route('**/status', (route) => route.fulfill({ json: { status: 'degraded', database: 'unreachable', setup: 'unknown' } }));
  await page.getByRole('button', { name: 'Try again' }).click();
  await expect(page.getByRole('alert')).toContainText('its database does not answer');
  await page.unroute('**/status');
  await page.getByRole('button', { name: 'Try again' }).click();

  await expect(page.getByRole('heading', { name: 'Setup', level: 1 })).toBeFocused();
  await expect(page.getByRole('button', { name: 'Lost your passkey?' })).toHaveCount(0);
  for (const colorScheme of ['light', 'dark'] as const) {
    await page.emulateMedia({ colorScheme });
    for (const size of WIDTHS) {
      await page.setViewportSize(size);
      await expectUsable(page);
    }
  }
  await expect(page.getByRole('checkbox', { name: 'Remember me' })).not.toBeChecked();
  const create = page.getByRole('button', { name: 'Create passkey' });
  await create.click();
  await expect(page.getByRole('alert')).toHaveText('Please enter a name with at most 64 characters.');
  await page.getByLabel('Username').fill(USER);
  await create.click();
  await expect(page.getByRole('alert')).toHaveText('Please enter the code from the Pi.');
  await page.getByLabel('Setup Code').fill('AAAA-AAAA-AAAA');
  await create.click();
  await expect(page.getByRole('alert')).toContainText('The code is wrong, expired or already used.');

  await page.getByLabel('Setup Code').fill(code);
  const completion = page.waitForRequest('**/setup/complete');
  await page.keyboard.press('Enter');
  expect((await completion).postDataJSON()).toMatchObject({ device_name: 'Chrome (Linux)', is_persistent: false });
  await expect(page.getByRole('heading', { name: 'Checklists', level: 1 })).toBeVisible();
  await expect(page).toHaveURL(/\/app\/checklists$/);
}

/** Issues a Recovery Code as the Admin does on the Pi. */
function issueRecoveryCode(): string {
  return execFileSync(process.env.ISSUE_CODE!, ['recovery-code', USER], { encoding: 'utf8' }).split('\n')[0]!;
}

/** The recovery in the Android App: afterwards the phone has the only passkey and the only Session. */
async function replacePasskeyOnPhone(page: Page): Promise<void> {
  const begun = await askCore(page, 'POST', '/recovery/begin', { code: issueRecoveryCode() });
  passkey = createAndroidPasskey(begun.options);
  const completed = await askCore(page, 'POST', '/recovery/complete', {
    ceremony: begun.ceremony,
    answer: passkey.answer,
    device_name: PHONE,
  });
  phoneToken = completed.token;
}

test('the passkey of the Android App signs in, and the User lands at the target', async ({ page }) => {
  const completion = page.waitForRequest('**/sign-in/complete');
  await signIn(page, 'account');
  expect((await completion).postDataJSON()).toMatchObject({ is_persistent: false });

  await expect(page.getByRole('heading', { name: USER, level: 1 })).toBeVisible();
  await expect(page).toHaveURL(/\/app\/account$/);
  await expect(page.getByText('Chrome (Linux) · This device')).toBeVisible();
  await expect(page.getByText(PHONE)).toBeVisible();
  await expect(page).toHaveTitle('Account');

  await page.getByRole('link', { name: 'Today' }).click();
  await expect(page.getByRole('heading', { name: 'Today', level: 1 })).toBeFocused();
  await expect(page.getByText(USER)).toHaveCount(0);

  await page.getByRole('link', { name: 'Account' }).click();
  await page.getByRole('button', { name: 'Sign out on this device' }).click();
  await expectSignIn(page);
  await expect(page.getByRole('alert')).toHaveCount(0);
  await expect.poll(() => devices(page)).toEqual([PHONE]);
});

test('no address leads out of the Web App', async ({ page }) => {
  await addPasskey(page);
  for (const address of ['?target=https://example.net/', '//example.net/', 'https:%2F%2Fexample', 'unknown#//example.net']) {
    await page.goto(`/app/${address}`);
    await pressSignIn(page);
    await expect(page).toHaveURL(new RegExp(`^https://${process.env.DOMAIN}/app/today`));
  }
});

test('a device ends the Session of another one', async ({ page, browser }, testInfo) => {
  const otherPage = await browser.newPage({ baseURL: testInfo.project.use.baseURL! });
  await signIn(otherPage);
  await expect(otherPage.getByRole('heading', { name: USER })).toBeVisible();
  await otherPage.getByRole('link', { name: 'Today' }).click();

  await signIn(page);
  await page.getByRole('button', { name: 'Sign out: Chrome (Linux)' }).click();
  await expect(page.getByRole('button', { name: 'Sign out: Chrome (Linux)' })).toHaveCount(0);
  await expect(page.getByRole('heading', { name: 'Your devices' })).toBeFocused();
  await expect(page.getByText('Chrome (Linux) · This device')).toBeVisible();

  await otherPage.getByRole('link', { name: 'Account' }).click();
  await expectSignIn(otherPage);
  await expect(otherPage.getByRole('alert')).toContainText('Your Session is no longer valid');
  await otherPage.close();
});

/** A profile on the disk, unlike the private windows of the other tests; `usedProfile` starts its browser again. */
async function openProfile(playwright: PlaywrightWorkerArgs['playwright'], testInfo: TestInfo, usedProfile?: string) {
  const profile = usedProfile ?? (await mkdtemp(join(tmpdir(), 'web-app-profile-')));
  const { baseURL, launchOptions, locale } = testInfo.project.use;
  const context = await playwright.chromium.launchPersistentContext(profile, { ...launchOptions, baseURL: baseURL!, locale: locale! });
  return { context, profile, problems: watch(context) };
}

/** Searches all files of a closed profile. */
async function expectNoTrace(profile: string, texts: string[]): Promise<void> {
  const secrets = texts.map((text) => Buffer.from(text));
  for (const entry of await readdir(profile, { recursive: true, withFileTypes: true })) {
    if (!entry.isFile()) continue;
    const content = await readFile(join(entry.parentPath, entry.name));
    expect(secrets.filter((secret) => content.includes(secret)), entry.name).toEqual([]);
  }
}

test('leaving the page ends the Session and leaves nothing behind', async ({ playwright }, testInfo) => {
  test.setTimeout(90_000);
  const { context, profile, problems } = await openProfile(playwright, testInfo);
  try {
    const page = await context.newPage();
    const tokens: string[] = [];
    page.on('response', async (response) => {
      if (response.url().endsWith('/sign-in/complete') && response.ok()) tokens.push((await response.json()).token);
    });
    await signIn(page);
    await expect(page.getByRole('heading', { name: USER })).toBeVisible();
    expect(await storedData(page)).toEqual(NOTHING);
    expect(await context.cookies()).toEqual([]);
    expect(JSON.stringify(await page.evaluate(() => history.state))).not.toMatch(/Ada|token|session/i);

    await page.reload();
    await expectSignIn(page);
    await expect.poll(() => devices(page)).toEqual([PHONE]);

    await pressSignIn(page);
    await page.goto('/status');
    await expect.poll(() => devices(page)).toEqual([PHONE]);
    await page.goBack();
    await expectSignIn(page);

    // The browser can keep the page as it is for "Back". It must be empty as soon as `pagehide` is over.
    await pressSignIn(page);
    await expect(page.getByRole('heading', { name: USER })).toBeVisible();
    const keptPage = await page.evaluate(() => {
      dispatchEvent(new PageTransitionEvent('pagehide', { persisted: true }));
      return document.documentElement.outerHTML;
    });
    expect(keptPage).not.toContain(USER);
    expect(keptPage).not.toContain(PHONE);
    await expect.poll(() => devices(page)).toEqual([PHONE]);

    await pressSignIn(page);
    await expect(page.getByRole('heading', { name: USER })).toBeVisible();
    const reopened = await context.newPage();
    await page.close();
    await reopened.goto('account');
    await expectSignIn(reopened);
    await expect.poll(() => devices(reopened)).toEqual([PHONE]);
    expect(await storedData(reopened)).toEqual(NOTHING);
    await context.close();

    expect(tokens).toHaveLength(4);
    await expectNoTrace(profile, [USER, PHONE, ...tokens]);
    expect(problems).toEqual([]);
  } finally {
    await context.close();
    await rm(profile, { recursive: true, force: true });
  }
});

for (const colorScheme of ['light', 'dark'] as const) {
  test(`every page is usable in every width with ${colorScheme} colors`, async ({ page }) => {
    await page.emulateMedia({ colorScheme });
    await addPasskey(page);
    await page.goto('account');
    for (const size of WIDTHS) {
      await page.setViewportSize(size);
      await expectUsable(page);
    }
    await pressSignIn(page);
    for (const { layout, ...size } of WIDTHS) {
      await page.setViewportSize(size);
      for (const area of ['Today', 'Checklists', 'Account']) {
        await page.getByRole('link', { name: area }).click();
        await expect(page.getByRole('link', { name: area })).toHaveAttribute('aria-current', 'page');
        if (area === 'Account') await expect(page.getByText(PHONE)).toBeVisible();
        await expectUsable(page);
      }
      const navigation = (await page.getByRole('navigation', { name: 'Areas' }).boundingBox())!;
      expect(navigation.width > navigation.height, layout).toBe(layout === 'bar');
      expect((await page.getByRole('banner').boundingBox())!.height, layout).toBe(56);
    }
  });
}

/** Nothing is cut off, everything to press is at least 48 px large, and every text has enough contrast (WCAG 2.2 AA). */
async function expectUsable(page: Page): Promise<void> {
  const problems = await page.evaluate(() => {
    const canvas = new OffscreenCanvas(1, 1).getContext('2d', { willReadFrequently: true })!;
    const luminance = (color: string) => {
      canvas.clearRect(0, 0, 1, 1);
      canvas.fillStyle = color;
      canvas.fillRect(0, 0, 1, 1);
      const [red, green, blue] = [...canvas.getImageData(0, 0, 1, 1).data].map((value) => {
        const share = value / 255;
        return share <= 0.04045 ? share / 12.92 : ((share + 0.055) / 1.055) ** 2.4;
      });
      return 0.2126 * red! + 0.7152 * green! + 0.0722 * blue!;
    };
    const backgroundOf = (element: Element | null): string => {
      const color = element ? getComputedStyle(element).backgroundColor : 'Canvas';
      return color === 'rgba(0, 0, 0, 0)' ? backgroundOf(element!.parentElement) : color;
    };
    const found: string[] = [];
    if (document.documentElement.scrollWidth > innerWidth) found.push('the page is wider than the window');
    for (const element of document.querySelectorAll('a, button, label:has(input)')) {
      if (!element.checkVisibility()) continue;
      const { width, height } = element.getBoundingClientRect();
      if (width < 48 || height < 48) found.push(`${element.textContent.trim()}: ${width} x ${height} px`);
    }
    for (const element of document.querySelectorAll('body *')) {
      const isText = [...element.childNodes].some((node) => node.nodeType === Node.TEXT_NODE && node.textContent!.trim());
      // WCAG has no rule for the contrast of what is disabled.
      if (!isText || !element.checkVisibility() || element.closest(':disabled, [aria-disabled="true"]')) continue;
      const [darker, lighter] = [luminance(getComputedStyle(element).color), luminance(backgroundOf(element))].sort((a, b) => a - b);
      const contrast = (lighter! + 0.05) / (darker! + 0.05);
      if (contrast < 4.5) found.push(`${element.textContent!.trim()}: contrast ${contrast.toFixed(1)}`);
    }
    return found;
  });
  expect(problems).toEqual([]);
}

test('everything works with the keyboard', async ({ page }) => {
  await addPasskey(page);
  await page.goto('account');
  await expect(page.getByRole('heading', { name: 'Sign in' })).toBeFocused();
  await page.keyboard.press('Tab');
  await expect(page.getByRole('checkbox', { name: 'Remember me' })).toBeFocused();
  await expect(page.getByRole('checkbox', { name: 'Remember me' })).not.toBeChecked();
  await page.keyboard.press('Tab');
  await expect(page.getByRole('button', { name: 'Sign in with passkey' })).toBeFocused();
  await expect(async () => {
    if (await page.getByRole('button', { name: 'Sign in with passkey' }).isVisible()) await page.keyboard.press('Enter');
    await expect(page.getByRole('link', { name: 'Account' })).toBeVisible({ timeout: 2_000 });
  }).toPass();
  await expect(page.getByRole('heading', { level: 1 })).toBeFocused();
  await expect(page.getByText(PHONE)).toBeVisible();

  await page.keyboard.press('Tab');
  await expect(page.getByRole('button', { name: `Sign out: ${PHONE}` })).toBeFocused();
  await page.keyboard.press('Tab');
  await expect(page.getByRole('button', { name: 'Sign out on this device' })).toBeFocused();
  await page.keyboard.press('Enter');
  await expectSignIn(page);
});

test.describe('in German', () => {
  test.use({ locale: 'de-DE' });

  test('all texts are German', async ({ page }) => {
    await page.goto('checklists');
    await expect(page.locator('html')).toHaveAttribute('lang', 'de');
    await expect(page.getByRole('heading', { name: 'Anmelden' })).toBeVisible();
    // Without a passkey the browser refuses, and the page says so in words.
    const devTools = await page.context().newCDPSession(page);
    await devTools.send('WebAuthn.enable');
    await page.route('**/sign-in/begin', (route) => route.fulfill({ status: 503, json: { error: 'unavailable' } }));
    await page.getByRole('button', { name: 'Mit Passkey anmelden' }).click();
    await expect(page.getByRole('alert')).toHaveText('Der Core ist nicht bereit: Seine Datenbank antwortet nicht.');
  });
});

testChecklists({
  test,
  widths: WIDTHS,
  nothingStored: NOTHING,
  signIn,
  pressSignIn,
  askAsPhone: (page, method, path, body) => askCore(page, method, path, body, phoneToken),
  expectUsable,
  storedData,
  openProfile,
  expectNoTrace,
});

testConflicts({
  test,
  widths: WIDTHS,
  addPasskey,
  signIn,
  pressSignIn,
  askAsPhone: (page, method, path, body) => askCore(page, method, path, body, phoneToken),
  expectUsable,
  openProfile,
});

testRememberMe({
  test,
  user: USER,
  phone: PHONE,
  nothingStored: NOTHING,
  addPasskey,
  pressSignIn,
  expectSignIn,
  askAsPhone: (page, method, path, body) => askCore(page, method, path, body, phoneToken),
  endOtherSessions,
  devices,
  storedData,
  openProfile,
});

test.describe('recovery', () => {
  async function openRecovery(page: Page): Promise<void> {
    await page.goto('account');
    await page.getByRole('button', { name: 'Lost your passkey?' }).click();
    await expect(page.getByRole('heading', { name: 'Replace the passkey' })).toBeFocused();
  }

  const recover = (page: Page) => page.getByRole('button', { name: 'Create new passkey' }).click();

  test('outside the home network the page explains why it does not work', async ({ page }) => {
    await page.setExtraHTTPHeaders({ 'X-Test-Client': process.env.OUTSIDE_CLIENT! });
    await openRecovery(page);
    await page.getByLabel('Recovery Code').fill('AAAA-AAAA-AAAA');
    await recover(page);
    await expect(page.getByRole('alert')).toContainText('This works only in the home network');
    for (const size of WIDTHS) {
      await page.setViewportSize(size);
      await expectUsable(page);
    }
  });

  test('a cancelled dialog and a lost answer are explained', async ({ page }) => {
    await openRecovery(page);
    await page.evaluate(() => {
      navigator.credentials.create = () => Promise.reject(new DOMException('', 'NotAllowedError'));
    });
    await page.getByLabel('Recovery Code').fill(issueRecoveryCode());
    await recover(page);
    await expect(page.getByRole('alert')).toContainText('No passkey was created');

    await openRecovery(page);
    await addAuthenticator(page);
    await page.route('**/recovery/complete', (route) => route.abort());
    await page.getByLabel('Recovery Code').fill(issueRecoveryCode());
    await recover(page);
    await expect(page.getByRole('alert')).toContainText('The new passkey may be valid nevertheless');
  });

  test('a code replaces passkey and Sessions once, and leaves nothing behind', async ({ playwright }, testInfo) => {
    test.setTimeout(90_000);
    const { context, profile, problems } = await openProfile(playwright, testInfo);
    const addresses: string[] = [];
    context.on('request', (request) => addresses.push(request.url()));
    try {
      const page = await context.newPage();
      const { devTools, authenticatorId } = await addAuthenticator(page);
      await openRecovery(page);
      const code = issueRecoveryCode();
      const field = page.getByLabel('Recovery Code');

      // The browser can keep the page for "Back": the code must be gone when `pagehide` is over.
      await field.fill(code);
      await page.evaluate(() => dispatchEvent(new PageTransitionEvent('pagehide', { persisted: true })));
      await expect(field).toHaveValue('');

      await field.fill(code.toLowerCase());
      await recover(page);
      await expect(page.getByRole('heading', { name: USER, level: 1 })).toBeVisible();
      await expect(page.getByRole('listitem')).toHaveCount(1);
      await expect(page.getByText('Chrome (Linux) · This device')).toBeVisible();
      const { credentials } = await devTools.send('WebAuthn.getCredentials', { authenticatorId });
      expect(credentials).toMatchObject([{ isResidentCredential: true }]);
      const oldSession = await page.evaluate(
        async (token) => (await fetch('/me', { headers: { Authorization: `Bearer ${token}` } })).status,
        phoneToken,
      );
      expect(oldSession).toBe(401);
      expect(await storedData(page)).toEqual(NOTHING);
      expect(JSON.stringify(await page.evaluate(() => history.state))).not.toContain(code);

      await page.getByRole('button', { name: 'Sign out on this device' }).click();
      await expectSignIn(page);
      await pressSignIn(page);
      await expect(page.getByRole('heading', { name: USER, level: 1 })).toBeVisible();

      // The old passkey and the used code
      const otherPage = await context.newPage();
      await addPasskey(otherPage);
      await openRecovery(otherPage);
      await otherPage.getByLabel('Recovery Code').fill(code);
      await recover(otherPage);
      await expect(otherPage.getByRole('alert')).toContainText('The code is wrong, expired or already used.');
      await otherPage.getByRole('button', { name: 'Sign in with passkey' }).click();
      await expect(otherPage.getByRole('alert')).toContainText('The Core did not accept the passkey');

      await replacePasskeyOnPhone(otherPage); // for the tests after this one
      await context.close();
      expect(addresses.filter((address) => address.toUpperCase().includes(code))).toEqual([]);
      await expectNoTrace(profile, [USER, code, code.toLowerCase(), code.replaceAll('-', '')]);
      expect(problems).toEqual([]);
    } finally {
      await context.close();
      await rm(profile, { recursive: true, force: true });
    }
  });
});
