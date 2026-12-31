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

  close: 'Close',
  cancel: 'Cancel',
  save: 'Save',
  delete: 'Delete',

  todayRecent: 'Edited last',
  todayEmpty: 'Nothing here yet. Create your first checklist under “Checklists”.',
  path: 'Path',

  syncNow: 'Sync now',
  syncRunning: 'Syncing …',
  syncDone: 'Everything is synced',
  syncOffline: 'No connection to the Core',
  syncProblem: 'The sync does not work',
  syncAutomatic: 'The Web App syncs by itself after each change and when there is a connection again.',
  syncWaiting: (count: number) => (count === 1 ? '1 checklist is waiting for the sync.' : `${count} checklists are waiting for the sync.`),
  itemSynced: 'Synced',
  itemWaiting: 'Waiting for the sync',
  itemConflict: 'Changed differently on two devices',

  signOutQuestion: (count: number) =>
    count === 1
      ? '1 checklist has changes that the Core does not have yet. Signing out deletes them for good.'
      : `${count} checklists have changes that the Core does not have yet. Signing out deletes them for good.`,
  signOutAnyway: 'Delete and sign out',
  unsentInMemory: 'This tab still has changes that the Core does not have yet. Sign in to send them, and do not close the tab before.',
  unsentInDatabase: 'This browser still has changes that the Core does not have yet. Sign in to send them.',

  otherUser: 'Whose data is this?',
  otherUserQuestion: (count: number) =>
    count === 1
      ? 'Somebody else used this browser before. The Core may lack 1 checklist of theirs. If you continue, it is deleted for good. If you sign out, it stays for that User.'
      : `Somebody else used this browser before. The Core may lack ${count} checklists of theirs. If you continue, they are deleted for good. If you sign out, they stay for that User.`,
  sameNameQuestion: (count: number) =>
    count === 1
      ? 'Your account was set up again. 1 checklist from before is still in this browser, and the Core may lack it. Take it over into your account, or delete it for good?'
      : `Your account was set up again. ${count} checklists from before are still in this browser, and the Core may lack them. Take them over into your account, or delete them for good?`,
  takeOver: 'Take over',
  deleteAndContinue: 'Delete and continue',

  checklistsLoading: 'Loading checklists …',
  checklistsEmpty: 'No checklists yet.',
  checklist: 'Checklist',
  checklistNew: 'New checklist',
  checklistTitle: 'Title',
  checklistProgress: (checked: number, all: number) => `${checked} of ${all} checked`,
  checklistUnreadable: 'This checklist needs a newer version of the Web App.',
  checklistMissing: 'This checklist does not exist any more.',
  checklistNoEntries: 'No entries yet.',
  checklistChecked: 'Checked',
  checklistMore: 'More',
  checklistRename: 'Rename',
  checklistReorder: 'Reorder',
  checklistReorderDone: 'Done reordering',
  checklistReset: 'Reset check marks',
  checklistResetQuestion: 'Remove all check marks of this checklist?',
  checklistResetConfirm: 'Reset',
  checklistResetDone: 'All check marks are removed.',
  checklistDelete: 'Delete checklist',
  checklistDeleteQuestion: (title: string) => `Delete “${title}” on all your devices?`,
  checklistDeleteUnreadableQuestion: 'Delete this checklist on all your devices?',
  checklistDeleteVersions: 'All versions still to be decided on are deleted too.',
  conflictWhichTitle: 'Which title is right?',
  conflictWhichText: 'Which text is right?',
  conflictWhichVersion: 'Which version is right?',
  conflictKeepOrDelete: 'Keep or delete?',
  conflictEntryDeleted: (text: string) => `One device deleted “${text}”, another one changed it.`,
  conflictChecklistDeleted: 'One device deleted this checklist, another one changed it.',
  conflictUnreadable: 'You need a newer version of the Web App to decide. Until then all versions are kept.',
  conflictChecked: (text: string) => `${text} (checked)`,
  conflictKeep: 'Keep',
  conflictKeepAll: 'Keep all as entries',
  conflictApply: 'Apply',
  conflictLater: 'Later',
  entryConflict: (text: string) => `${text}: changed differently on two devices, decide`,
  entryNew: 'New entry',
  entryAdd: 'Add',
  entriesAdded: (count: number) => (count === 1 ? '1 entry added.' : `${count} entries added.`),
  entryEdit: 'Edit entry',
  entryText: 'Text',
  entryEditNamed: (text: string) => `Edit ${text}`,
  entryChecked: (text: string) => `Checked: ${text}`,
  entryUnchecked: (text: string) => `Not checked: ${text}`,
  entryDeleted: (text: string) => `Deleted: ${text}`,
  entryMoveUp: (text: string) => `Move ${text} up`,
  entryMoveDown: (text: string) => `Move ${text} down`,
  entryMoved: (text: string, place: number, count: number) => `${text}: place ${place} of ${count}`,
  textChangedMeanwhile: (current: string) =>
    `Another device changed this to “${current}” in the meantime. Save again to replace it.`,
  textTooLarge: 'The checklist would become too large.',
  notStored:
    'The browser could not store this change. Its storage may be full or blocked, or a newer version of the Web App is open in another tab. Please try again.',

  signIn: 'Sign in',
  signInText: 'Sign in with the passkey that you also use in the App.',
  signInForeignComputer:
    'On a computer that is not yours, choose your phone in the dialog of the browser and scan the QR code. The passkey stays on the phone.',
  rememberMe: 'Remember me',
  rememberMeText:
    'This browser then stores your Session and all your checklists until you sign out, so that they also work without a network; the browser can delete them by itself. Choose this only on your own computer: without it, closing or reloading this tab signs you out.',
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
  changeRejected: 'The Core did not accept a change. It stays in this browser, and the Web App sends it again with the next sync.',
  sessionEnded:
    'Your Session is no longer valid: signed out on another device, or not used for too long. Please sign in again.',
  signOutNotConfirmed:
    'This browser has forgotten you, but the Core did not confirm the sign-out. Its Session ends by itself after 24 hours without use, or after 90 days if you chose “Remember me”. You can end it at once in the device list on another device.',
  storageFailed:
    'The browser could not use its storage. It may be full or blocked, or a newer version of the Web App is open in another tab: then reload the page. Without “Remember me” the sign-in works without the storage.',
  storageDeleted:
    'The data of the Web App is gone from the storage of this browser: you signed out in another tab, or the browser deleted it. Please sign in again.',
  unsentInTab:
    'This tab has changes that the Core does not have yet, and so has the storage of this browser. Please sign in without “Remember me” first, so that those of this tab go out.',
  dataNotDeleted:
    'You are signed out, but this browser could not delete your data. Please delete the data of this website in the settings of the browser.',
};

export type Texts = typeof en;
