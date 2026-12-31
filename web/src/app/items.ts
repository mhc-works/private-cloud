import { Injectable, computed, effect, inject, signal, untracked } from '@angular/core';

import { Checklists, checklistsIn } from '../logic/checklists.ts';
import { MemoryItemStore, type LocalItem, type LocalOwner } from '../logic/item-store.ts';
import { LocalItems } from '../logic/local-items.ts';
import { Sync, isWorthRepeating, syncSummary, type SyncStatus } from '../logic/sync.ts';
import { Session } from './session.ts';

/** As in the open Android App. */
const RETRY_DELAY_MILLISECONDS = 60_000;

/** A text that the User has not saved yet, and the one that they changed. */
export interface Draft {
  seen: string;
  text: string;
}

/** The Items of this tab for the user interface, and their Sync, which runs by itself. */
@Injectable({ providedIn: 'root' })
export class Items {
  private readonly session = inject(Session);
  private readonly stored = signal<{ owner: LocalOwner | undefined; items: LocalItem[] }>({ owner: undefined, items: [] });
  private readonly status = signal<SyncStatus>({ isRunning: false, result: undefined, hasNetwork: true });
  private readonly localItems = new LocalItems(new MemoryItemStore(), async () => {
    const stored = await this.localItems.read();
    if (stored.owner?.userId !== this.stored().owner?.userId) this.drafts.clear();
    this.stored.set(stored);
  });
  private readonly sync = new Sync(
    this.localItems,
    { token: () => this.session.token(), request: (call, token) => this.session.request(call, token) },
    (status) => this.statusChanged(status),
  );
  private retry: ReturnType<typeof setTimeout> | undefined;

  readonly checklists = new Checklists(this.localItems, () => this.requestSync());
  /** Half-typed texts stay here while the User is on another page. */
  readonly drafts = new Map<string, Draft>();
  readonly syncStatus = this.status.asReadonly();
  /** How many Items wait for the Sync. */
  readonly waitingCount = computed(() => this.stored().items.filter(({ queue }) => queue.length > 0).length);
  readonly syncSummary = computed(() => syncSummary(this.status(), this.waitingCount()));
  /** The Items belong to the User of the current Session. Until the Core has said so, nobody may see them. */
  private readonly areOpen = computed(() => this.session.isActive() && this.stored().owner?.token === this.session.token());
  readonly areLoaded = computed(() => this.areOpen() && this.stored().owner?.isComplete === true);
  /** The one edited last first. */
  readonly allChecklists = computed(() => (this.areLoaded() ? checklistsIn(this.stored().items) : []));
  /** Items of another User for which the current one has to decide. */
  readonly otherUser = computed(() => {
    const { isRunning, result } = this.status();
    return !isRunning && result?.kind === 'otherUser' ? result : undefined;
  });

  constructor() {
    const { onLine } = navigator;
    this.sync.networkChanged(onLine);
    effect(() => {
      if (this.session.isActive()) untracked(() => void this.sync.run());
    });
    addEventListener('online', () => {
      this.sync.networkChanged(true);
      this.requestSync();
    });
    addEventListener('offline', () => this.sync.networkChanged(false));
    document.addEventListener('visibilitychange', () => this.syncIfVisible());
    addEventListener('beforeunload', (event) => {
      if (this.waitingCount() > 0) event.preventDefault();
    });
    // The browser can keep the page for "Back".
    addEventListener('pagehide', () => void this.localItems.deleteAll());
  }

  requestSync(): void {
    if (this.session.isActive()) void this.sync.request();
  }

  /** Also deletes what the Core does not have yet. */
  async signOut(): Promise<void> {
    const token = this.session.token();
    const ended = this.session.signOut();
    if (token !== undefined) await this.localItems.deleteAllOf(token);
    await ended;
  }

  // --- Decisions on `otherUser` ---

  async takeOver(user: LocalOwner): Promise<void> {
    await this.localItems.takeOver(user);
    await this.sync.run();
  }

  async deleteAndContinue(): Promise<void> {
    await this.localItems.deleteAll();
    await this.sync.run();
  }

  private statusChanged(status: SyncStatus): void {
    this.status.set(status);
    clearTimeout(this.retry);
    // Also the Core can be back while the network stays the same, for example after a restart.
    if (!status.isRunning && isWorthRepeating(status.result)) {
      this.retry = setTimeout(() => this.syncIfVisible(), RETRY_DELAY_MILLISECONDS);
    }
  }

  private syncIfVisible(): void {
    if (document.visibilityState === 'visible') this.requestSync();
  }
}
