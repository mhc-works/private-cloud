import { ApplicationRef, Injectable, computed, effect, inject, signal } from '@angular/core';

import type { DefaultApi } from '../api/generated/index.ts';
import { StorageBlocked } from '../logic/browser-database.ts';
import { askCore, failed, type CoreAnswer } from '../logic/core-connection.ts';
import type { Failure } from '../logic/failure.ts';
import { StorageError } from '../logic/item-store.ts';
import { recover, setUp } from '../logic/registration.ts';
import { keepProgramFiles } from '../logic/service-worker.ts';
import { signIn } from '../logic/sign-in.ts';
import { SessionData, type TabMessage } from './session-data.ts';

/** The Session of this tab: its start, its requests and its end. `SessionData` holds the token. */
@Injectable({ providedIn: 'root' })
export class Session {
  private readonly application = inject(ApplicationRef);
  private readonly data = inject(SessionData);
  readonly token = this.data.token;
  readonly isActive = computed(() => this.token() !== undefined);
  /** Until this tab knows whether the browser has a Session. */
  readonly isLoading = signal(true);
  /** A sign-in, Setup or recovery is running. */
  readonly isStarting = signal(false);
  /** The User chose "Remember me" for the next Session. */
  readonly remembersNext = signal(false);
  /** The Core has a User, so the Setup is over. */
  readonly hasUser = signal(false);
  /** Why there is no Session, if the User should know. */
  readonly failure = signal<Failure | undefined>(undefined);

  constructor() {
    void this.load();
    this.data.onNotStored = () => void this.follow();
    this.data.otherTabs.addEventListener('message', ({ data: message }: MessageEvent<TabMessage>) => {
      if (message.kind === 'signedOut' && this.data.belongsTo(message.token)) {
        this.data.forget();
        this.failure.set(undefined);
      } else if (message.kind === 'sessionChanged') {
        void this.follow();
      }
    });
    document.addEventListener('visibilitychange', () => {
      if (document.visibilityState === 'visible') void this.follow();
    });
    addEventListener('pagehide', () => this.leavePage());
    addEventListener('pageshow', ({ persisted }) => {
      if (persisted) void this.load();
    });
    effect(() => {
      if (this.isActive()) this.remembersNext.set(false);
      if (this.data.isRemembered()) keepProgramFiles();
    });
  }

  signIn(): Promise<void> {
    return this.start(signIn);
  }

  setUp(name: string, code: string): Promise<void> {
    return this.start((isRemembered) => setUp(name, code, isRemembered));
  }

  recover(code: string): Promise<void> {
    return this.start((isRemembered) => recover(code, isRemembered));
  }

  private async start(getToken: (isRemembered: boolean) => Promise<CoreAnswer<string>>): Promise<void> {
    if (this.isStarting()) return;
    this.isStarting.set(true);
    this.failure.set(undefined);
    try {
      const isRemembered = this.remembersNext();
      const answer = await getToken(isRemembered);
      if (answer.ok) {
        this.hasUser.set(true);
        const failure = isRemembered ? await this.remember(answer.value) : void (await this.data.startInMemory(answer.value));
        this.failure.set(failure);
      } else {
        this.failure.set(answer.failure);
      }
    } finally {
      this.isStarting.set(false);
    }
  }

  /** A Session that the browser cannot store ends at once. */
  private async remember(token: string): Promise<Failure | undefined> {
    try {
      const started = await this.data.startRemembered(token);
      if (started !== false) {
        if (started.replacedToken !== undefined) endSession(started.replacedToken);
        return undefined;
      }
      endSession(token);
      return { kind: 'unsentInTab' };
    } catch (error) {
      endSession(token);
      if (!(error instanceof StorageError)) throw error;
      return { kind: 'storageFailed' };
    }
  }

  /** Opens the Session in the database, if there is one. */
  private async load(): Promise<void> {
    try {
      const token = (await this.data.storedSession())?.token;
      if (token !== undefined) {
        await this.data.open(token);
        this.hasUser.set(true);
      } else {
        this.data.forget(); // a page that the browser kept for "Back" can still have a Session
      }
    } catch (error) {
      this.data.forget();
      // Without "Remember me" nothing needs a storage that the User blocks.
      if (!(error instanceof StorageBlocked)) this.failure.set({ kind: 'storageFailed' });
    }
    this.isLoading.set(false);
  }

  /** Other tabs share the database, and the browser can delete it: this tab does the same as they. */
  private async follow(): Promise<void> {
    const isIndependent = () => this.isLoading() || this.isStarting() || (this.isActive() && !this.data.isRemembered());
    if (isIndependent()) return;
    const stored = await this.data.storedSession().catch(() => null);
    if (stored === null || isIndependent() || stored?.token === this.token()) return;
    if (stored?.token !== undefined) {
      if (this.data.hasUnsentInMemory()) return;
      this.failure.set(undefined);
      this.hasUser.set(true);
      return this.data.open(stored.token);
    }
    // Without the database the Items of this tab are the only copy.
    this.data.close(stored === undefined ? this.data.items() : undefined);
    this.failure.set({ kind: stored === undefined ? 'storageDeleted' : 'sessionEnded' });
  }

  /**
   * Every request with the Session goes through here: if the Core no longer knows the Session, the browser forgets it. With
   * its own `token` a Sync never goes on in the Session of another User.
   */
  async request<T>(call: (api: DefaultApi) => Promise<T>, token = this.token()): Promise<CoreAnswer<T>> {
    if (token === undefined) return failed({ kind: 'sessionEnded' });
    const answer = await askCore(call, token);
    if (!answer.ok && answer.failure.kind === 'sessionEnded' && this.token() === token) {
      this.failure.set(answer.failure);
      // If the token stays in the database, the next tab learns from the Core that it is no longer valid.
      await this.data.endSession(token).catch(() => undefined);
    }
    return answer;
  }

  /** The browser forgets the User at once, whatever the Core answers. `keepsItems`: those of the previous User stay. */
  async signOut({ keepsItems }: { keepsItems: boolean }): Promise<void> {
    const token = this.token();
    if (token === undefined) return;
    const ended = askCore((api) => api.signOut(), token);
    this.failure.set(undefined);
    try {
      const otherToken = await this.data.signOut(keepsItems);
      if (otherToken !== undefined) endSession(otherToken);
    } catch (error) {
      if (!(error instanceof StorageError)) throw error;
      return this.failure.set({ kind: 'dataNotDeleted' });
    }
    const answer = await ended;
    if (!answer.ok && answer.failure.kind !== 'sessionEnded' && !this.isActive()) {
      this.failure.set({ kind: 'signOutNotConfirmed' });
    }
  }

  /** The browser can keep the page for "Back". So nothing of the User may be on it any more when this returns. */
  private leavePage(): void {
    if (this.data.isRemembered()) {
      this.isLoading.set(true);
    } else if (this.isActive()) {
      void askCore((api) => api.signOut({ keepalive: true }), this.token());
    }
    this.data.leave();
    this.application.tick();
  }
}

/** Without waiting: a Session that nobody uses any more also ends by itself. */
function endSession(token: string): void {
  void askCore((api) => api.signOut(), token);
}
