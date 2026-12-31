import type { ErrorCode } from '../api/generated/index.ts';

const errorCodes: Record<`${ErrorCode}`, string> = {
  invalid_input: 'The Core rejected the input. Please check it and try again.',
  unknown_ceremony: 'That took too long. Please try again.',
  passkey_rejected: 'The Core did not accept the passkey.',
  not_signed_in: 'You are not signed in. Please sign in with your passkey.',
  sign_in_rejected: 'The Core did not accept the passkey. Does it belong to a User of this Core?',
  invalid_code: 'The code is wrong, expired or already used. Get a new one on the Pi and try again.',
  admin_only: 'Only the Admin can do this.',
  confirmation_rejected: 'The confirmation with the passkey failed. Nothing was changed. Try again.',
  unknown_session: 'This device is already signed out.',
  unknown_operation: 'The Core does not know this request. Please reload the page.',
  setup_completed: 'This Core is already set up. The Setup works only once.',
  backup_not_ready: 'The Backup is not ready for this. It needs a confirmed password and a target that works.',
  internal: 'The Core has an internal error. Please try again later.',
  unavailable: 'The Core is not ready: its database does not answer.',
};

/** English is the source. `Texts` makes the build fail if another language lacks a text. */
export const en = {
  language: 'en',
  appName: 'MHC Private Cloud',
  tryAgain: 'Try again',

  areas: 'Areas',
  today: 'Today',
  checklists: 'Checklists',
  checklistsNotHereYet: 'Your checklists are not in the browser yet. Until then, use them in the App on your phone.',

  signIn: 'Sign in',
  signInText: 'Sign in with the passkey that you also use in the App.',
  signInForeignComputer:
    'On a computer that is not yours, choose your phone in the dialog of the browser and scan the QR code. The passkey stays on the phone.',
  signInTabOnly: 'You stay signed in only as long as this tab is open. Reloading the page signs you out too.',
  signInStart: 'Sign in with passkey',
  signInRunning: 'Signing in …',

  coreChecking: 'Checking the Core …',
  coreNotReady: 'The Core is not ready',

  setup: 'Setup',
  setupText:
    'This Core has no User yet. The first User becomes Admin and signs in with a passkey; there is no password. The Setup works only in the home network.',
  setupName: 'Username',
  setupNameHelp: 'You need it only to recover a lost passkey.',
  setupCode: 'Setup Code',
  setupStart: 'Create passkey',
  setupRunning: 'Setup is running …',

  recoveryOpen: 'Lost your passkey?',
  recovery: 'Replace the passkey',
  recoveryText:
    'The Admin gets the Recovery Code on the Pi. With it you create a new passkey here. All previous passkeys and all Sessions on other devices end. This works only in the home network.',
  recoveryCode: 'Recovery Code',
  recoveryCodeName: 'name',
  recoveryStart: 'Create new passkey',
  recoveryRunning: 'Replacing the passkey …',

  codeCommand: 'On the Pi:',
  passkeyStorage:
    'Save the passkey in your password manager or on your phone. If it is only on this computer, it does not work in the App, and it is lost with the computer.',

  account: 'Account',
  accountLoading: 'Loading devices …',
  devices: 'Your devices',
  deviceWithoutName: 'Device without a name',
  currentDevice: (name: string) => `${name} · This device`,
  lastUsed: (time: string) => `Last used: ${time}`,
  signOutDevice: 'Sign out',
  signOutNamedDevice: (name: string) => `Sign out: ${name}`,
  signOut: 'Sign out on this device',

  errorCodes,
  unknownErrorCode: (status: number) =>
    `The Core reports an error that this page does not know (HTTP ${status}). Please reload the page or try again later.`,
  httpError: (status: number) => `The Core does not answer as expected (HTTP ${status}). Please try again later.`,
  tooManyRequests: 'Too many requests. Please wait a moment and try again.',
  unreachable: 'The Core is not reachable. Please check the connection.',
  timedOut: 'The Core does not answer in time. Please check the connection.',
  unexpectedAnswer: 'Something unexpected answered instead of the Core. Please try again later.',
  noPasskeyUsed: 'No passkey was used: the dialog was closed, it took too long, or there is no passkey for this Core here.',
  noPasskeyCreated:
    'No passkey was created: the dialog was closed, it took too long, or the device has no screen lock. Please try again.',
  passkeysNotSupported: 'This browser is too old for the sign-in. Please update it.',
  passkeyProblem: 'The browser could not use a passkey. Please try again.',
  nameInvalid: 'Please enter a name with at most 64 characters.',
  codeMissing: 'Please enter the code from the Pi.',
  homeNetworkOnly:
    'This works only in the home network, so that nobody outside gets access. Please connect this device to the Wi-Fi at home and try again. If it is already connected, the domain does not lead it directly to the Pi: turn off “secure DNS” in the browser and a VPN. If that does not help, the Admin finds the settings for the DNS at home in deploy/README.md, under “Setup”.',
  setupUnanswered:
    'The answer of the Core got lost. The Setup may be complete nevertheless: then this page shows the sign-in, and you sign in with the passkey you just created. Otherwise please try again.',
  recoveryUnanswered:
    'The answer of the Core got lost. The new passkey may be valid nevertheless: please sign in with it. If that does not work, get a new Recovery Code on the Pi.',
  sessionEnded:
    'Your Session is no longer valid: signed out on another device, or not used for 24 hours. Please sign in again.',
  signOutNotConfirmed:
    'This browser has forgotten you, but the Core did not confirm the sign-out. Its Session ends at the latest after 24 hours without use. You can end it at once in the device list on another device.',
};

export type Texts = typeof en;
