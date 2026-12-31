import { Injectable, computed, effect, inject, signal, untracked } from '@angular/core';

import { Checklists, checklistsIn } from '../logic/checklists.ts';
import { StorageError, type LocalOwner } from '../logic/item-store.ts';
import { LocalItems } from '../logic/local-items.ts';
import { Sync, isWorthRepeating, syncSummary, type SyncStatus } from '../logic/sync.ts';
import { SessionData, type TabMessage } from './session-data.ts';
import { Session } from './session.ts';

/** As in the open Android App. */
const RETRY_DELAY_MILLISECONDS = 60_000;
const SYNC_LOCK = 'private-cloud-sync';

/** The Items of this tab for the user interface, and their Sync, which runs by itself. */
@Injectable({ providedIn: 'root' })
export class Items {
  private readonly session = inject(Session);
  private readonly data = inject(SessionData);
  private readonly status = signal<SyncStatus>({ isRunning: false, result: undefined, hasNetwork: true });
  private readonly localItems = new LocalItems(this.data, async () => {
    this.data.tellOtherTabs({ kind: 'itemsChanged' });
    await this.showItems();
  });
  private readonly sync = new Sync(
    this.localItems,
    {
      token: () => this.session.token(),
      request: (call, token) => this.session.request(call, token),
      // Without "Remember me" every tab has Items of its own.
      exclusively: async (sync) => (this.data.isRemembered() ? navigator.locks.request(SYNC_LOCK, sync) : sync()),
    },
    (status) => this.statusChanged(status),
  );
  private retry: ReturnType<typeof setTimeout> | undefined;

  readonly checklists = new Checklists(this.localItems, () => this.requestSync());
  readonly drafts = this.data.drafts;
  readonly syncStatus = this.status.asReadonly();
  /** How many Items wait for the Sync. */
  readonly waitingCount = computed(() => this.data.items().items.filter(({ queue }) => queue.length > 0).length);
  readonly syncSummary = computed(() => syncSummary(this.status(), this.waitingCount()));
  /** The Items belong to the User of the current Session. Until the Core has said so, nobody may see them. */
  private readonly areOpen = computed(() => this.session.isActive() && this.data.items().owner?.token === this.session.token());
  readonly areLoaded = computed(() => this.areOpen() && this.data.items().owner?.isComplete === true);
  /** The one edited last first. */
  readonly allChecklists = computed(() => (this.areLoaded() ? checklistsIn(this.data.items().items) : []));
  /** Items of another User for which the current one has to decide. */
  readonly otherUser = computed(() => {
    const { isRunning, result } = this.status();
    return !isRunning && result?.kind === 'otherUser' ? result : undefined;
  });

  constructor() {
    const { onLine } = navigator;
    this.sync.networkChanged(onLine);
    effect(() => {
      if (this.session.token() !== undefined) untracked(() => void this.sync.run());
    });
    this.data.otherTabs.addEventListener('message', ({ data: message }: MessageEvent<TabMessage>) => {
      if (!this.data.isRemembered()) return;
      if (message.kind === 'itemsChanged') void this.showItems();
      if (message.kind === 'synced') this.sync.showResult(message.result);
    });
    addEventListener('online', () => {
      this.sync.networkChanged(true);
      this.requestSync();
    });
    addEventListener('offline', () => this.sync.networkChanged(false));
    document.addEventListener('visibilitychange', () => this.syncIfVisible());
    addEventListener('beforeunload', (event) => {
      if (this.data.hasUnsentInMemory()) event.preventDefault();
    });
  }

  requestSync(): void {
    if (this.session.isActive()) void this.sync.request();
  }

  // --- Decisions on `otherUser` ---

  async takeOver(user: LocalOwner): Promise<void> {
    await this.localItems.takeOver(user).catch(asksAgain);
    await this.sync.run();
  }

  async deleteAndContinue(): Promise<void> {
    await this.localItems
      .deleteAll()
      .then(() => this.data.deleteCopied())
      .catch(asksAgain);
    await this.sync.run();
  }

  /** The change is stored in any case, so a failure here is only one of the display. */
  private async showItems(): Promise<void> {
    try {
      await this.data.read();
    } catch (error) {
      if (!(error instanceof StorageError)) throw error;
      this.sync.showResult({ kind: 'failed', failure: { kind: 'storageFailed' } });
    }
  }

  private statusChanged(status: SyncStatus): void {
    const { isRunning, result } = status;
    const isOwnResult = this.status().isRunning && !isRunning;
    this.status.set(status);
    if (isOwnResult && result !== undefined) {
      this.data.tellOtherTabs({ kind: 'synced', result });
      if (result.kind === 'done') void this.data.deleteCopied().catch(asksAgain);
    }
    clearTimeout(this.retry);
    // Also the Core can be back while the network stays the same, for example after a restart.
    if (!isRunning && isWorthRepeating(result)) {
      this.retry = setTimeout(() => this.syncIfVisible(), RETRY_DELAY_MILLISECONDS);
    }
  }

  private syncIfVisible(): void {
    if (document.visibilityState === 'visible') this.requestSync();
  }
}

/** Nothing changed, so the next Sync comes to the same question or says that the storage does not work. */
function asksAgain(error: unknown): void {
  if (!(error instanceof StorageError)) throw error;
}
