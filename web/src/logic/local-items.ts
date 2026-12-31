import type { ChangedItem, Changes, PushResult, PushedRevision, Rejection } from '../api/generated/index.ts';
import type { ItemRows, ItemStore, LocalItem, LocalOwner, QueuedRevision } from './item-store.ts';

/** Of one Item, the same limit as in the Core. */
export const MAXIMUM_CONTENT_BYTES = 256 * 1024;
/** The Core takes 1 MB. The JSON around a content can double its size, and a slow network must send it in time. */
const MAXIMUM_PUSH_CONTENT_BYTES = MAXIMUM_CONTENT_BYTES;
const MAXIMUM_REVISIONS_PER_PUSH = 100;

/**
 * Items of another User that the Core may lack. The current User has to decide. `successor` is the current User if they
 * may take over the Items (`LocalItems.takeOver`).
 */
export interface OtherUser {
  count: number;
  successor: LocalOwner | undefined;
}

/** What an Item shows. */
export type ItemState = Pick<LocalItem, 'encoding' | 'content' | 'deleted'>;

export function sizeInBytes(text: string): number {
  return new TextEncoder().encode(text).length;
}

/**
 * The Items in this browser and the queue of the changes that the Core does not have yet: the same rules as `LocalItems` of
 * the Android App. Every step is one transaction, so the Web App can stop at any point without losing or doubling a change.
 *
 * The Sync names its Session with the token. If the Items no longer belong to this Session, because the User signed out in
 * the meantime, a step does nothing and returns `undefined`.
 */
export class LocalItems {
  private readonly store: ItemStore;
  /** After every step that can have changed something. The step ends only when this is done. */
  private readonly onChange: () => Promise<void>;

  constructor(store: ItemStore, onChange: () => Promise<void> = async () => {}) {
    this.store = store;
    this.onChange = onChange;
  }

  read(): Promise<{ owner: LocalOwner | undefined; items: LocalItem[] }> {
    return this.store.transaction(async (rows) => ({ owner: await rows.owner(), items: await rows.items() }));
  }

  // --- Changes of the User ---

  /** Stores a new Item and returns its ID. Without an owner nothing is stored: the User just signed out. */
  create(module: string, itemType: string, encoding: string, content: string): Promise<string | undefined> {
    return this.change(async (rows) => {
      if ((await rows.owner()) === undefined) return undefined;
      const id = crypto.randomUUID();
      const state = { encoding, content, deleted: false };
      const item = { id, module, itemType, revisionId: null, ...state, editedAt: 0, queue: [], conflicts: [] };
      await rows.putItem(changed(item, state));
      return id;
    });
  }

  /**
   * Changes the current state of an Item; `undefined` from `change` leaves it as it is. With `decidedVersionIds` the new
   * state is what the User decided on these Conflict versions, also if it is the old one.
   */
  update(id: string, change: (item: LocalItem) => ItemState | undefined, decidedVersionIds: string[] = []): Promise<void> {
    return this.change(async (rows) => {
      const item = await rows.item(id);
      const state = item && change(item);
      if (item === undefined || state === undefined) return;
      const isSame = state.encoding === item.encoding && state.content === item.content && state.deleted === item.deleted;
      if (!isSame || decidedVersionIds.length > 0) await rows.putItem(changed(item, state, decidedVersionIds));
    });
  }

  // --- Owner ---

  /**
   * Gives the Items to the User of a new Session. The Items of another User are deleted, unless the Core may lack some of
   * them: because they still wait for the Sync, or because the Core has lost data since then (`dataState` is another one).
   * Then nothing changes, and the result says what the User has to decide.
   *
   * If the Core has lost data of the same User, all Items wait for the Sync from now on, so a sign-out warns.
   */
  claim(user: { id: string; name: string }, token: string, dataState: string | undefined): Promise<OtherUser | undefined> {
    return this.change(async (rows) => {
      const newOwner = { userId: user.id, userName: user.name, token, lastChange: 0, dataState: null, isComplete: false };
      const owner = await rows.owner();
      if (owner?.userId === user.id) {
        const current = { ...owner, userName: user.name, token };
        const isOtherState = dataState !== undefined && owner.dataState !== null && owner.dataState !== dataState;
        if (isOtherState) await queueAll(rows, current, dataState);
        else await rows.putOwner(current);
        return undefined;
      }
      if (owner !== undefined) {
        const isOtherState = owner.dataState !== (dataState ?? null);
        const atRisk = (await rows.items()).filter((item) => item.queue.length > 0 || (isOtherState && !item.deleted));
        if (atRisk.length > 0) return { count: atRisk.length, successor: canPass(owner, newOwner) ? newOwner : undefined };
      }
      await rows.deleteAll();
      await rows.putOwner(newOwner);
      return undefined;
    });
  }

  /** After the User decided on `OtherUser`: the Items become those of `user`, and the next Sync sends all of them. */
  takeOver(user: LocalOwner): Promise<void> {
    return this.change(async (rows) => {
      const owner = await rows.owner();
      if (owner !== undefined && canPass(owner, user)) await queueAll(rows, user, null);
    });
  }

  /** Deletes everything, also what waits for the Sync. */
  deleteAll(): Promise<void> {
    return this.change((rows) => rows.deleteAll());
  }

  /** After a sign-out. The Items of a previous User stay if this Session never owned them. */
  async deleteAllOf(token: string): Promise<void> {
    await this.changeOwned(token, (rows) => rows.deleteAll());
  }

  // --- Sending ---

  /** Whose Items these are and how far the browser has fetched them. */
  owner(token: string): Promise<LocalOwner | undefined> {
    return this.store.transaction(async (rows) => {
      const owner = await rows.owner();
      return owner?.token === token ? owner : undefined;
    });
  }

  /** The next Revisions for one request, without those in `sentIds`. From now on they do not change any more. */
  startSending(token: string, sentIds: ReadonlySet<string>): Promise<PushedRevision[] | undefined> {
    return this.changeOwned(token, async (rows) => {
      const batch: PushedRevision[] = [];
      let bytes = 0;
      const items = (await rows.items()).toSorted((one, other) => one.editedAt - other.editedAt);
      for (const item of items) {
        let { queue } = item;
        for (const revision of item.queue) {
          if (sentIds.has(revision.id)) continue;
          bytes += sizeInBytes(revision.content);
          const isFull = batch.length === MAXIMUM_REVISIONS_PER_PUSH || (batch.length > 0 && bytes > MAXIMUM_PUSH_CONTENT_BYTES);
          if (isFull) return batch;
          batch.push(pushed(item, revision));
          queue = queue.map((queued) => (queued === revision ? { ...queued, isSending: true } : queued));
          await rows.putItem({ ...item, queue });
        }
      }
      return batch;
    });
  }

  /**
   * Takes over what the Core said to each Revision. A rejected Revision stays in the queue with everything that came after
   * it at the same Item. Returns why Revisions were rejected.
   */
  finishSending(token: string, results: PushResult[]): Promise<Rejection[] | undefined> {
    return this.changeOwned(token, async (rows) => {
      const rejections: Rejection[] = [];
      const waiting = (await rows.items()).filter(({ queue }) => queue.length > 0);
      for (const { revision_id: id, outcome, rejection } of results) {
        const index = waiting.findIndex(({ queue }) => queue.some((queued) => queued.id === id));
        const item = waiting[index];
        const revision = item?.queue.find((queued) => queued.id === id);
        if (item === undefined || revision === undefined) continue;
        // After a reload the browser also sends Revisions that the Core made itself. It still has this one.
        const isKnown = rejection === 'id_taken' && id === item.revisionId;
        if (outcome !== 'rejected' || isKnown) {
          waiting[index] = { ...item, revisionId: id, queue: item.queue.filter((queued) => queued !== revision) };
        } else {
          if (rejection !== null) rejections.push(rejection);
          // The Core did not store the Revision, so it may change again.
          const parentId = rejection === 'unknown_parent' ? null : revision.parentId;
          const resolves = [...new Set(item.queue.flatMap((queued) => queued.resolves))];
          waiting[index] = { ...item, queue: [revisionOf(item, id, parentId, resolves)] };
        }
        await rows.putItem(waiting[index]);
      }
      return rejections;
    });
  }

  /**
   * The Core has an older state than the browser, for example after a restore: fetch everything again and send what the
   * Core lacks. The Core ignores a Revision that it has, so the browser sends the one of every Item. It counts as sent: a
   * later change must not take its ID.
   */
  reload(token: string, dataState: string): Promise<true | undefined> {
    return this.changeOwned(token, async (rows, owner) => {
      await queueAll(rows, owner, dataState);
      return true as const;
    });
  }

  // --- Fetching ---

  /**
   * Stores a page of changes. An Item with a change of this browser keeps its state: the Core merges that change when it
   * arrives and then names the Item again.
   */
  storeChanges(token: string, page: Changes): Promise<true | undefined> {
    return this.changeOwned(token, async (rows, owner) => {
      for (const fetched of page.items) {
        const waits = ((await rows.item(fetched.id))?.queue.length ?? 0) > 0;
        if (!waits) await rows.putItem(localItem(fetched));
      }
      await rows.putOwner({
        ...owner,
        lastChange: page.last_change,
        dataState: page.data_state,
        isComplete: owner.isComplete || !page.has_more,
      });
      return true as const;
    });
  }

  private async change<T>(step: (rows: ItemRows) => Promise<T>): Promise<T> {
    const result = await this.store.transaction(step);
    await this.onChange();
    return result;
  }

  private changeOwned<T>(token: string, step: (rows: ItemRows, owner: LocalOwner) => Promise<T>): Promise<T | undefined> {
    return this.change(async (rows) => {
      const owner = await rows.owner();
      return owner?.token === token ? step(rows, owner) : undefined;
    });
  }
}

/** Changes that were never sent become one Revision. */
function changed(item: LocalItem, state: ItemState, decidedVersionIds: string[] = []): LocalItem {
  const [last] = item.queue.slice(-1);
  const isNew = last === undefined || last.isSending;
  const revision = isNew
    ? revisionOf(state, crypto.randomUUID(), last?.id ?? item.revisionId, decidedVersionIds)
    : revisionOf(state, last.id, last.parentId, [...new Set([...last.resolves, ...decidedVersionIds])]);
  return {
    ...item,
    ...state,
    editedAt: Date.now(),
    queue: [...(isNew ? item.queue : item.queue.slice(0, -1)), revision],
    conflicts: item.conflicts
      .map((conflict) => ({ ...conflict, versions: conflict.versions.filter(({ id }) => !decidedVersionIds.includes(id)) }))
      .filter(({ versions }) => versions.length > 0),
  };
}

function revisionOf(state: ItemState, id: string, parentId: string | null, resolves: string[] = []): QueuedRevision {
  const { encoding, content, deleted } = state;
  return { id, parentId, encoding, content, deleted, isSending: false, resolves };
}

async function queueAll(rows: ItemRows, owner: LocalOwner, dataState: string | null): Promise<void> {
  for (const item of await rows.items()) {
    if (item.queue.length > 0 || item.revisionId === null) continue;
    await rows.putItem({ ...item, queue: [{ ...revisionOf(item, item.revisionId, null), isSending: true }] });
  }
  await rows.putOwner({ ...owner, lastChange: 0, dataState });
}

/** The Core has no two Users with one name: the previous one is gone there, and `user` is the same person again. */
function canPass(owner: LocalOwner, user: LocalOwner): boolean {
  return owner.userName === user.userName;
}

function pushed(item: LocalItem, revision: QueuedRevision): PushedRevision {
  return {
    id: revision.id,
    item_id: item.id,
    module: item.module,
    item_type: item.itemType,
    parent_id: revision.parentId,
    encoding: revision.encoding,
    content: revision.content,
    deleted: revision.deleted,
    resolves: revision.resolves,
  };
}

function localItem({ id, module, item_type, revision, conflicts }: ChangedItem): LocalItem {
  return {
    id,
    module,
    itemType: item_type,
    revisionId: revision.id,
    encoding: revision.encoding,
    content: revision.content,
    deleted: revision.deleted,
    editedAt: Date.parse(revision.created_at),
    queue: [],
    conflicts,
  };
}
