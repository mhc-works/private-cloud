import { Injectable, computed, signal } from '@angular/core';

import { BrowserDatabase, SessionNotStored, StorageBlocked } from '../logic/browser-database.ts';
import {
  MemoryItemStore, ignoreStorageError, isWaiting, readAll, type ItemRows, type ItemStore, type StoredItems,
} from '../logic/item-store.ts';
import type { SyncResult } from '../logic/sync.ts';

const NOTHING: StoredItems = { owner: undefined, items: [] };

/** A text that the User has not saved yet, and the one that they changed. */
export interface Draft {
  seen: string;
  text: string;
}

/** What a tab tells the others that share the database with it. */
export type TabMessage =
  /** The User signed out. `token` is that of the Session whose Items are gone. */
  | { kind: 'signedOut'; token: string | undefined }
  /** The Session in the database started or ended. */
  | { kind: 'sessionChanged' }
  | { kind: 'itemsChanged' }
  | { kind: 'synced'; result: SyncResult };

/**
 * The token and the Items of this tab. Without "Remember me" they are only in the memory of the tab and never meet the
 * database. With it they are in the database, and all tabs with "Remember me" share them.
 */
@Injectable({ providedIn: 'root' })
export class SessionData implements ItemStore {
  private readonly database = new BrowserDatabase();
  private memory = new MemoryItemStore();
  /** The memory holds a copy of the Items that an ended Session left in the database. */
  private isCopyOfDatabase = false;
  private readonly tokenInUse = signal<string | undefined>(undefined);
  private readonly remembered = signal(false);
  private readonly shown = signal({ ...NOTHING, areInDatabase: false });
  readonly token = this.tokenInUse.asReadonly();
  readonly isRemembered = this.remembered.asReadonly();
  /** As this tab read them last, also without a Session. */
  readonly items = this.shown.asReadonly();
  /** Changes that go with the tab. */
  readonly hasUnsentInMemory = computed(() => !this.shown().areInDatabase && this.shown().items.some(isWaiting));
  /** Half-typed texts stay here while the User is on another page. Only in memory. */
  readonly drafts = new Map<string, Draft>();
  private draftsUserId: string | undefined;
  readonly otherTabs = new BroadcastChannel('private-cloud');
  /** The Session of this tab is no longer in the database. */
  onNotStored = (): void => {};

  async transaction<T>(step: (rows: ItemRows) => Promise<T>): Promise<T> {
    const token = this.token();
    if (!this.isRemembered() || token === undefined) return this.memory.transaction(step);
    try {
      return await this.database.itemsOf(token).transaction(step);
    } catch (error) {
      if (error instanceof SessionNotStored) this.onNotStored();
      throw error;
    }
  }

  async read(): Promise<void> {
    const token = this.token();
    if (token === undefined && this.isRemembered()) return; // see `leave`
    let areInDatabase = token !== undefined && this.isRemembered();
    let stored = await this.transaction(readAll);
    if (token === undefined && stored.owner === undefined) {
      areInDatabase = true;
      stored = (await this.database.itemsWithoutSession().catch(() => undefined)) ?? NOTHING;
    }
    // Whoever changed the Session meanwhile reads again.
    if (token !== this.token()) return;
    const userId = stored.owner?.userId;
    if (userId !== undefined && userId !== this.draftsUserId) {
      this.drafts.clear();
      this.draftsUserId = userId;
    }
    this.shown.set({ ...stored, areInDatabase });
  }

  tellOtherTabs(message: TabMessage): void {
    if (this.isRemembered()) this.otherTabs.postMessage(message);
  }

  // --- Start ---

  storedSession(): Promise<{ token: string | undefined } | undefined> {
    return this.database.session();
  }

  /** The Session in the database, which this or another tab started. */
  async open(token: string): Promise<void> {
    this.memory = new MemoryItemStore();
    this.isCopyOfDatabase = false;
    this.remembered.set(true);
    this.tokenInUse.set(token);
    await this.read().catch(ignoreStorageError); // the Sync says what is wrong
  }

  /**
   * After a sign-in with "Remember me". Returns the token of the Session that it replaced, or `false` if this tab and the
   * database both have unsent changes. Then, and after a `StorageError`, nothing changed.
   */
  async startRemembered(token: string): Promise<{ replacedToken: string | undefined } | false> {
    const started = await this.database.start(token, await this.memory.transaction(readAll));
    if (started === false) return false;
    await this.open(token);
    this.tellOtherTabs({ kind: 'sessionChanged' });
    void navigator.storage?.persist(); // the browser may refuse
    return started;
  }

  /** After a sign-in without "Remember me". Changes that an ended Session left in the database go out from the memory. */
  async startInMemory(token: string): Promise<void> {
    if ((await this.memory.transaction(readAll)).owner === undefined) {
      const left = await this.database.itemsWithoutSession().catch(() => undefined);
      this.isCopyOfDatabase = left !== undefined;
      this.memory = new MemoryItemStore(left);
    }
    this.remembered.set(false);
    this.tokenInUse.set(token);
    await this.read();
  }

  /** The Core or the new User no longer needs what an ended Session left in the database. */
  async deleteCopied(): Promise<void> {
    if (!this.isCopyOfDatabase) return;
    await this.database.deleteIf((token) => token === undefined);
    this.isCopyOfDatabase = false;
  }

  // --- End ---

  /** The Core no longer knows the Session. The Items stay for the next one of the same User. */
  async endSession(token: string): Promise<void> {
    if (this.isRemembered()) {
      this.close();
      try {
        await this.database.endSession(token);
      } finally {
        this.otherTabs.postMessage({ kind: 'sessionChanged' } satisfies TabMessage);
      }
    } else {
      this.tokenInUse.set(undefined);
    }
    await this.read();
  }

  /** The Session is no longer in the database, or no longer valid. `kept` stays in the memory, hidden. */
  close(kept = NOTHING): void {
    this.memory = new MemoryItemStore(kept);
    this.isCopyOfDatabase = false;
    this.remembered.set(false);
    this.tokenInUse.set(undefined);
    this.shown.set({ ...kept, areInDatabase: false });
    void this.read();
  }

  /** Whether this tab holds something of a Session that ended with a sign-out in another tab. */
  belongsTo(token: string | undefined): boolean {
    // The tab may have looked before the message came. Then it took the deletion for one by the browser and kept the Items.
    return this.isRemembered() || (token !== undefined && this.items().owner?.token === token);
  }

  /** Forgets everything of the User in this tab. */
  forget(): void {
    this.drafts.clear();
    this.close();
  }

  /** The browser can keep the page for "Back". Nothing of the User is on it until it opens the Session again. */
  leave(): void {
    if (this.isRemembered()) this.tokenInUse.set(undefined);
    else this.forget();
  }

  /** How many Items a sign-out deletes for good. */
  async unsentCount(): Promise<number> {
    const { owner, items } = this.items();
    const isMissingSome = owner !== undefined && !this.isRemembered();
    const inDatabase = isMissingSome ? await this.database.itemsOfUser(owner.userId).catch(() => undefined) : undefined;
    const unsent = [...items, ...(inDatabase ?? [])].filter(isWaiting);
    return new Set(unsent.map(({ id }) => id)).size;
  }

  /**
   * After a sign-out. Deletes everything of this User from the browser, also what "Remember me" in another tab stored, and
   * returns the token of that Session. With `keepsItems` the Items of the previous User stay for that User.
   */
  async signOut(keepsItems: boolean): Promise<string | undefined> {
    const token = this.token();
    if (token === undefined) return undefined;
    const isRemembered = this.isRemembered();
    const { owner } = this.items();
    const staysInMemory = keepsItems && !isRemembered && !this.isCopyOfDatabase;
    // Before the deletion, so that no tab takes it for one by the browser.
    this.tellOtherTabs({ kind: 'signedOut', token });
    if (staysInMemory) this.close(this.items());
    else this.forget();
    try {
      if (keepsItems) {
        if (isRemembered) await this.database.endSession(token);
        return undefined;
      }
      if (isRemembered) {
        await this.database.deleteIf((stored) => stored === token);
        return undefined;
      }
      const deleted = await this.database
        .deleteIf((_, stored) => owner !== undefined && stored?.userId === owner.userId)
        .catch((error: unknown) => {
          if (!(error instanceof StorageBlocked)) throw error;
          return undefined; // nothing was stored
        });
      if (deleted !== undefined) {
        this.otherTabs.postMessage({ kind: 'signedOut', token: deleted.owner?.token } satisfies TabMessage);
      }
      return deleted?.token;
    } finally {
      await this.read();
    }
  }
}
