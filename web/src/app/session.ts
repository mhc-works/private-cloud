import { ApplicationRef, Injectable, computed, inject, signal } from '@angular/core';

import type { DefaultApi } from '../api/generated/index.ts';
import { askCore, failed, type CoreAnswer } from '../logic/core-connection.ts';
import type { Failure } from '../logic/failure.ts';
import { recover, setUp } from '../logic/registration.ts';
import { signIn } from '../logic/sign-in.ts';

/** The Session of this tab. The token is only in memory, so it is gone with the tab. */
@Injectable({ providedIn: 'root' })
export class Session {
  private readonly application = inject(ApplicationRef);
  private readonly currentToken = signal<string | undefined>(undefined);
  readonly token = this.currentToken.asReadonly();
  readonly isActive = computed(() => this.token() !== undefined);
  /** A sign-in, Setup or recovery is running. */
  readonly isStarting = signal(false);
  /** The Core has a User, so the Setup is over. */
  readonly hasUser = signal(false);
  /** Why there is no Session, if the User should know. */
  readonly failure = signal<Failure | undefined>(undefined);

  constructor() {
    addEventListener('pagehide', () => this.leavePage());
  }

  signIn(): Promise<void> {
    return this.start(signIn);
  }

  setUp(name: string, code: string): Promise<void> {
    return this.start(() => setUp(name, code));
  }

  recover(code: string): Promise<void> {
    return this.start(() => recover(code));
  }

  private async start(getToken: () => Promise<CoreAnswer<string>>): Promise<void> {
    if (this.isStarting()) return;
    this.isStarting.set(true);
    this.failure.set(undefined);
    const answer = await getToken();
    this.isStarting.set(false);
    if (!answer.ok) return this.failure.set(answer.failure);
    this.hasUser.set(true);
    this.currentToken.set(answer.value);
  }

  /**
   * Every request with the Session goes through here: if the Core no longer knows the Session, the browser forgets it. With
   * its own `token` a Sync never goes on in the Session of another User.
   */
  async request<T>(call: (api: DefaultApi) => Promise<T>, token = this.token()): Promise<CoreAnswer<T>> {
    if (token === undefined) return failed({ kind: 'sessionEnded' });
    const answer = await askCore(call, token);
    if (!answer.ok && answer.failure.kind === 'sessionEnded' && this.token() === token) this.forget(answer.failure);
    return answer;
  }

  /** The browser forgets the User at once, whatever the Core answers. */
  async signOut(): Promise<void> {
    const ended = this.request((api) => api.signOut());
    this.forget();
    const answer = await ended;
    if (!answer.ok && answer.failure.kind !== 'sessionEnded' && !this.isActive()) {
      this.failure.set({ kind: 'signOutNotConfirmed' });
    }
  }

  private forget(reason?: Failure): void {
    this.currentToken.set(undefined);
    this.failure.set(reason);
  }

  /** The browser can keep the page for "Back". So nothing of the User may be on it any more when this returns. */
  private leavePage(): void {
    if (!this.isActive()) return;
    void this.request((api) => api.signOut({ keepalive: true }));
    this.forget();
    this.application.tick();
  }
}
