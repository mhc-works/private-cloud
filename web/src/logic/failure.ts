import type { ErrorCode } from '../api/generated/index.ts';

/**
 * Why something did not work. The logic only says what happened; the user interface chooses the text (`texts/`).
 * A failure never contains a token, an answer of the passkey or the text of an exception.
 */
export type Failure =
  /** The Core rejected the request with a code of the contract. */
  | { kind: 'rejected'; code: ErrorCode }
  /** The Core rejected the request with a code that this version of the Web App does not know. */
  | { kind: 'unknownErrorCode'; status: number }
  /** An HTTP error without a code of the Core, for example from the proxy. */
  | { kind: 'httpError'; status: number }
  | { kind: 'tooManyRequests' }
  | { kind: 'unreachable' }
  | { kind: 'timedOut' }
  /** Something answered, but not as the contract says. */
  | { kind: 'unexpectedAnswer' }
  /** The User cancelled, took too long, or has no passkey here. The browser does not say which. */
  | { kind: 'noPasskeyUsed' }
  /** The same while creating a passkey. */
  | { kind: 'noPasskeyCreated' }
  /** The browser is too old for passkeys. */
  | { kind: 'passkeysNotSupported' }
  | { kind: 'passkeyProblem' }
  | { kind: 'nameInvalid' }
  | { kind: 'codeMissing' }
  /** nginx lets Setup and recovery through only from the home network. */
  | { kind: 'homeNetworkOnly' }
  /** The answer to the last step got lost, so the Core may have the new passkey. */
  | { kind: 'setupUnanswered' }
  | { kind: 'recoveryUnanswered' }
  /** Signed out, ended on another device, or expired. */
  | { kind: 'sessionEnded' }
  /** The browser forgot the Session, but the Core may still have it. */
  | { kind: 'signOutNotConfirmed' }
  /** The Core did not accept a change. It stays in the queue. */
  | { kind: 'changeRejected' }
  /** The browser could not read or write its storage: full, blocked, or already used by a newer version of the Web App. */
  | { kind: 'storageFailed' }
  /** The Session is gone from the storage: the browser deleted it. */
  | { kind: 'storageDeleted' }
  /** Tab and storage both have changes that the Core lacks, so the tab cannot start to use the storage. */
  | { kind: 'unsentInTab' }
  /** The User signed out, but the browser could not delete the data. */
  | { kind: 'dataNotDeleted' };
