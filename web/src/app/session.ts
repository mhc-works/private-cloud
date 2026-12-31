import { ApplicationRef, Injectable, computed, inject, signal } from '@angular/core';

import type { DefaultApi } from '../api/generated/index.ts';
import { askCore, failed, type CoreAnswer } from '../logic/core-connection.ts';
import type { Failure } from '../logic/failure.ts';
import { signIn } from '../logic/sign-in.ts';

/** The Session of this tab. The token is only in memory, so it is gone with the tab. */
@Injectable({ providedIn: 'root' })
export class Session {
  private readonly application = inject(ApplicationRef);
  private readonly token = signal<string | undefined>(undefined);
  readonly isActive = computed(() => this.token() !== undefined);
  /** Why there is no Session, if the User should know. */
  readonly failure = signal<Failure | undefined>(undefined);

  constructor() {
    addEventListener('pagehide', () => this.leavePage());
  }

  async signIn(): Promise<void> {
    this.failure.set(undefined);
    const answer = await signIn();
    if (answer.ok) this.token.set(answer.value);
    else this.failure.set(answer.failure);
  }

  /** Every request with the Session goes through here: if the Core no longer knows the Session, the browser forgets it. */
  async request<T>(call: (api: DefaultApi) => Promise<T>): Promise<CoreAnswer<T>> {
    const token = this.token();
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
    this.token.set(undefined);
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
