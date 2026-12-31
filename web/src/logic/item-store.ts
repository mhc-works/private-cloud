import type { Conflict } from '../api/generated/index.ts';

/** A Revision that the Core does not have yet, as far as the browser knows. */
export interface QueuedRevision {
  id: string;
  parentId: string | null;
  encoding: string;
  content: string;
  deleted: boolean;
  /**
   * It was sent at least once, so the Core may have it. It never changes again: the Core ignores another content with the
   * same ID. A further change becomes the next Revision.
   */
  isSending: boolean;
  /** The IDs of the Conflict versions on which the User decided with this Revision. */
  resolves: string[];
}

/** An Item as the browser shows it, with the changes that still wait for the Sync. */
export interface LocalItem {
  id: string;
  module: string;
  itemType: string;
  /** The latest Revision of this Item that the Core has, as far as the browser knows; `null` until it has one. */
  revisionId: string | null;
  encoding: string;
  content: string;
  deleted: boolean;
  /** Milliseconds since the epoch. */
  editedAt: number;
  /** In the order of sending. */
  queue: QueuedRevision[];
  /** With all versions, as the Core sent them. */
  conflicts: Conflict[];
}

/** Whose Items these are, and how far the browser has fetched them. */
export interface LocalOwner {
  userId: string;
  /** Unique in the Core. */
  userName: string;
  /** Of the Session for which the Core named this User. */
  token: string;
  /** The `since` of the next request. */
  lastChange: number;
  /** The state of the data that `lastChange` counts in. A restore of the Core changes it. `null` until the Core named it. */
  dataState: string | null;
  /** The browser once had every Item. Before, a missing Item says nothing. */
  isComplete: boolean;
}

/** It has a change that the Core lacks, as far as the browser knows. */
export function isWaiting({ queue }: LocalItem): boolean {
  return queue.length > 0;
}

export interface StoredItems {
  owner: LocalOwner | undefined;
  items: LocalItem[];
}

/** The browser could not read or write its storage. The step changed nothing. */
export class StorageError extends Error {}

/** For `catch`, where nothing is lost without the storage: only every other error goes on. */
export function ignoreStorageError(error: unknown): void {
  if (!(error instanceof StorageError)) throw error;
}

/** The rows inside one step of an `ItemStore`. Nothing that a step got from them may change: it puts a new object. */
export interface ItemRows {
  owner(): Promise<LocalOwner | undefined>;
  putOwner(owner: LocalOwner): Promise<void>;
  item(id: string): Promise<LocalItem | undefined>;
  items(): Promise<LocalItem[]>;
  putItem(item: LocalItem): Promise<void>;
  /** Items and owner. */
  deleteAll(): Promise<void>;
}

/** Where the Items are. */
export interface ItemStore {
  /**
   * Runs one step at a time and keeps all of its changes, or none if it fails. A step awaits only the rows, because a
   * transaction of a database in the browser ends as soon as it has to wait for anything else.
   */
  transaction<T>(step: (rows: ItemRows) => Promise<T>): Promise<T>;
}

export async function readAll(rows: ItemRows): Promise<StoredItems> {
  return { owner: await rows.owner(), items: await rows.items() };
}

/** Only in memory, so everything is gone with the tab. */
export class MemoryItemStore implements ItemStore {
  private items: Map<string, LocalItem>;
  private owner: LocalOwner | undefined;
  private lastStep: Promise<unknown> = Promise.resolve();

  constructor({ owner, items }: StoredItems = { owner: undefined, items: [] }) {
    this.items = new Map(items.map((item) => [item.id, item]));
    this.owner = owner;
  }

  transaction<T>(step: (rows: ItemRows) => Promise<T>): Promise<T> {
    const result = this.lastStep.then(async () => {
      const items = new Map(this.items);
      let owner = this.owner;
      const value = await step({
        owner: async () => owner,
        putOwner: async (changed) => void (owner = changed),
        item: async (id) => items.get(id),
        items: async () => [...items.values()],
        putItem: async (item) => void items.set(item.id, item),
        deleteAll: async () => {
          items.clear();
          owner = undefined;
        },
      });
      this.items = items;
      this.owner = owner;
      return value;
    });
    this.lastStep = result.catch(() => undefined);
    return result;
  }
}
