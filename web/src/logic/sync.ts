import type { DefaultApi } from '../api/generated/index.ts';
import type { CoreAnswer } from './core-connection.ts';
import type { Failure } from './failure.ts';
import { StorageError } from './item-store.ts';
import type { LocalItems, OtherUser } from './local-items.ts';

/** Collects quick changes into one Sync: nginx in front of the Core takes only 10 requests per second. */
const COLLECTING_MILLISECONDS = 500;
const HTTP_SERVER_ERROR = 500;

export type SyncResult =
  /** Core and browser have the same state, apart from changes made since then. */
  | { kind: 'done' }
  /** What the Core does not have yet stays in the queue. */
  | { kind: 'failed'; failure: Failure }
  /** The browser still has Items of another User. */
  | ({ kind: 'otherUser' } & OtherUser)
  /** Nobody is signed in any more. */
  | { kind: 'noSession' };

/** `result` is that of the last Sync. `hasNetwork` is what the browser says. */
export interface SyncStatus {
  isRunning: boolean;
  result: SyncResult | undefined;
  hasNetwork: boolean;
}

export type SyncSummary =
  /** Core and browser have the same state. */
  | 'done'
  /** The next Sync probably brings Core and browser to the same state. */
  | 'waiting'
  /** The Web App works without the Core and syncs by itself when it is back. */
  | 'offline'
  /** Without the User it does not get better, or only by chance. */
  | 'problem';

/** The state in one word. A running Sync does not change it, so that it does not flicker. */
export function syncSummary({ result, hasNetwork }: SyncStatus, waitingCount: number): SyncSummary {
  const summary = resultSummary(result, waitingCount);
  return hasNetwork || summary === 'problem' ? summary : 'offline';
}

function resultSummary(result: SyncResult | undefined, waitingCount: number): SyncSummary {
  if (result?.kind === 'done') return waitingCount === 0 ? 'done' : 'waiting';
  if (result?.kind !== 'failed') return 'waiting';
  const { failure } = result;
  if (failure.kind === 'unreachable' || failure.kind === 'timedOut') return 'offline';
  return isTemporary(failure) ? 'waiting' : 'problem';
}

/** For example while the Core restarts behind its proxy. */
function isTemporary(failure: Failure): boolean {
  return (
    failure.kind === 'tooManyRequests' ||
    (failure.kind === 'rejected' && failure.code === 'unavailable') ||
    (failure.kind === 'httpError' && failure.status >= HTTP_SERVER_ERROR)
  );
}

/** Whether the same Sync can succeed later without the User. */
export function isWorthRepeating(result: SyncResult | undefined): boolean {
  return result?.kind === 'failed' && result.failure.kind !== 'changeRejected';
}

/** Every request names its token, so a Sync never goes on with the Session of another User. */
export interface SyncSession {
  token(): string | undefined;
  request<T>(call: (api: DefaultApi) => Promise<T>, token: string): Promise<CoreAnswer<T>>;
  /** Runs `sync` while no other tab with the same Items runs one. */
  exclusively(sync: () => Promise<SyncResult>): Promise<SyncResult>;
}

/** Ends a Sync at once, from any depth. */
class SyncStop extends Error {
  readonly result: SyncResult;

  constructor(result: SyncResult) {
    super();
    this.result = result;
  }
}

/** Exchanges the Items of this browser with the Core (ADR 0002): the same rules as `Sync` of the Android App. */
export class Sync {
  private readonly items: LocalItems;
  private readonly session: SyncSession;
  private readonly onStatus: (status: SyncStatus) => void;
  private status: SyncStatus = { isRunning: false, result: undefined, hasNetwork: true };
  private lastRun: Promise<unknown> = Promise.resolve();
  private isRequested = false;
  private isCollecting = false;

  constructor(items: LocalItems, session: SyncSession, onStatus: (status: SyncStatus) => void = () => {}) {
    this.items = items;
    this.session = session;
    this.onStatus = onStatus;
  }

  networkChanged(hasNetwork: boolean): void {
    this.setStatus({ hasNetwork });
  }

  /** For example of another tab with the same Items. */
  showResult(result: SyncResult): void {
    if (!this.status.isRunning) this.setStatus({ result });
  }

  /** Asks for a Sync. Several requests shortly after each other start one. */
  async request(): Promise<void> {
    this.isRequested = true;
    if (this.isCollecting) return;
    this.isCollecting = true;
    while (this.isRequested) {
      await new Promise((resolve) => setTimeout(resolve, COLLECTING_MILLISECONDS));
      this.isRequested = false;
      await this.run();
    }
    this.isCollecting = false;
  }

  /** One at a time: another one starts when this one is over. */
  run(): Promise<SyncResult> {
    const run = this.lastRun.then(async () => {
      this.setStatus({ isRunning: true });
      const result = await this.exchangeAlone();
      // After a success there is a network, also if the browser says something else.
      this.setStatus({ isRunning: false, result, hasNetwork: this.status.hasNetwork || result.kind === 'done' });
      return result;
    });
    this.lastRun = run;
    return run;
  }

  private setStatus(change: Partial<SyncStatus>): void {
    this.status = { ...this.status, ...change };
    this.onStatus(this.status);
  }

  private async exchangeAlone(): Promise<SyncResult> {
    try {
      return await this.session.exclusively(() => this.exchange());
    } catch (error) {
      if (error instanceof SyncStop) return error.result;
      // The client does not check the answers. One with another form fails somewhere in the step that reads it.
      return { kind: 'failed', failure: { kind: error instanceof StorageError ? 'storageFailed' : 'unexpectedAnswer' } };
    }
  }

  private async exchange(): Promise<SyncResult> {
    const token = this.session.token();
    if (token === undefined) return { kind: 'noSession' };
    return (await this.claim(token)) ?? (await this.pushAndFetch(token));
  }

  private async claim(token: string): Promise<SyncResult | undefined> {
    if ((await this.items.owner(token)) !== undefined) return undefined;
    const user = await this.ask(token, (api) => api.getMe());
    const hasOwner = (await this.items.read()).owner !== undefined;
    const dataState = hasOwner ? (await this.ask(token, (api) => api.listChanges({ since: 0 }))).data_state : undefined;
    if (this.session.token() !== token) return { kind: 'noSession' };
    const otherUser = await this.items.claim(user, token, dataState);
    return otherUser && { kind: 'otherUser', ...otherUser };
  }

  private async pushAndFetch(token: string): Promise<SyncResult> {
    let hasReloaded = false;
    while (true) {
      const rejections = await this.push(token);
      const owner = owned(await this.items.owner(token));
      const since = owner.lastChange;
      const page = await this.ask(token, (api) => api.listChanges({ since }));
      // New changes can catch up with `since` after a restore of the Core. Only the other state shows it then.
      const isOtherState = owner.dataState !== null && owner.dataState !== page.data_state;
      if (page.reload_required || isOtherState || rejections.includes('unknown_parent')) {
        if (hasReloaded) return { kind: 'failed', failure: { kind: 'unexpectedAnswer' } };
        hasReloaded = true;
        owned(await this.items.reload(token, page.data_state));
        continue;
      }
      // Without progress the Core would be asked forever.
      if (page.has_more && page.last_change <= since) return { kind: 'failed', failure: { kind: 'unexpectedAnswer' } };
      owned(await this.items.storeChanges(token, page));
      if (page.has_more) continue;
      return rejections.length === 0 ? { kind: 'done' } : { kind: 'failed', failure: { kind: 'changeRejected' } };
    }
  }

  /** Sends the whole queue once, in several requests if necessary. Returns why Revisions were rejected. */
  private async push(token: string): Promise<string[]> {
    const rejections: string[] = [];
    const sentIds = new Set<string>();
    while (true) {
      const revisions = owned(await this.items.startSending(token, sentIds));
      if (revisions.length === 0) return rejections;
      const { results } = await this.ask(token, (api) => api.pushRevisions({ pushRequest: { revisions } }));
      rejections.push(...owned(await this.items.finishSending(token, results)));
      for (const { id } of revisions) sentIds.add(id);
    }
  }

  private async ask<T>(token: string, call: (api: DefaultApi) => Promise<T>): Promise<T> {
    const answer = await this.session.request(call, token);
    if (answer.ok) return answer.value;
    throw new SyncStop(
      answer.failure.kind === 'sessionEnded' ? { kind: 'noSession' } : { kind: 'failed', failure: answer.failure },
    );
  }
}

/** The Items no longer belong to the Session of this Sync. */
function owned<T>(result: T | undefined): T {
  if (result === undefined) throw new SyncStop({ kind: 'noSession' });
  return result;
}
