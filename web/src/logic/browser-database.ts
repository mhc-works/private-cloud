import { StorageError, isWaiting, readAll, type ItemRows, type ItemStore, type LocalItem, type LocalOwner, type StoredItems } from './item-store.ts';

const DATABASE_NAME = 'private-cloud';
/** Raise it with every change to the stores or the form of their rows, and add a step to `upgrade`. */
const DATABASE_VERSION = 1;
const ITEMS = 'items';
const SESSION = 'session';
/** Between the last check and the end of a deletion no other tab may start a Session. */
const LOCK = 'private-cloud-session';

/** Another tab ended the Session, or the browser deleted the database. */
export class SessionNotStored extends StorageError {}

/** The User blocks the storage in the browser, so nothing can be in it. */
export class StorageBlocked extends StorageError {}

interface Rows extends ItemRows {
  token(): Promise<string | undefined>;
  putToken(token: string): Promise<void>;
  deleteToken(): Promise<void>;
}

/**
 * The Session with "Remember me" and its Items, for all tabs of this browser. Without a Session it can still hold changes
 * that the Core lacks.
 *
 * It opens the database for each step and closes it again. So no tab ever blocks another one that deletes or upgrades it,
 * and only `start` creates it: a late step cannot bring back what a sign-out deleted.
 */
export class BrowserDatabase {
  /** `undefined` without a database. */
  session(): Promise<{ token: string | undefined } | undefined> {
    // Of a blocked storage only the lock says for sure that it is blocked.
    return withLock(() => inDatabase(async (rows) => ({ token: await rows.token() })));
  }

  /** The Items of the Session with this token. Without this Session every step fails with `SessionNotStored`. */
  itemsOf(token: string): ItemStore {
    return {
      transaction: async (step) => {
        const answer = await inDatabase(async (rows) => ((await rows.token()) === token ? { value: await step(rows) } : undefined));
        if (answer === undefined) throw new SessionNotStored();
        return answer.value;
      },
    };
  }

  /** What an ended Session left. */
  itemsWithoutSession(): Promise<StoredItems | undefined> {
    return inDatabase(async (rows) => ((await rows.token()) === undefined ? readAll(rows) : undefined));
  }

  itemsOfUser(userId: string): Promise<LocalItem[] | undefined> {
    return inDatabase(async (rows) => ((await rows.owner())?.userId === userId ? rows.items() : []));
  }

  /**
   * Stores a new Session. The Items of the tab come with it, unless there are already others; `false` if that would lose
   * a change. `replacedToken` belongs to the Session that was there before.
   */
  start(token: string, fromTab: StoredItems): Promise<{ replacedToken: string | undefined } | false> {
    return withLock(async () => {
      const answer = await inDatabase(async (rows) => {
        if ((await rows.owner()) === undefined) {
          if (fromTab.owner !== undefined) await rows.putOwner(fromTab.owner);
          for (const item of fromTab.items) await rows.putItem(item);
        } else if (fromTab.items.some(isWaiting)) {
          return false;
        }
        const replacedToken = await rows.token();
        await rows.putToken(token);
        return { replacedToken };
      }, true);
      return answer!;
    });
  }

  /** The Session ended. The Items stay for the next one of the same User. */
  async endSession(token: string): Promise<void> {
    await inDatabase(async (rows) => {
      if ((await rows.token()) === token) await rows.deleteToken();
    });
  }

  /** Deletes the whole database if `isMeant`, and returns whose Session was in it. */
  deleteIf(
    isMeant: (token: string | undefined, owner: LocalOwner | undefined) => boolean,
  ): Promise<{ token: string | undefined; owner: LocalOwner | undefined } | undefined> {
    return withLock(async () => {
      const deleted = await inDatabase(async (rows) => {
        const [token, owner] = [await rows.token(), await rows.owner()];
        if (!isMeant(token, owner)) return undefined;
        await rows.deleteAll();
        await rows.deleteToken();
        return { token, owner };
      });
      if (deleted !== undefined) await answerTo(indexedDB.deleteDatabase(DATABASE_NAME));
      return deleted;
    });
  }
}

/** Each version adds to the one before: it never deletes a row, because the Core may lack it. */
function upgrade(database: IDBDatabase, oldVersion: number): void {
  if (oldVersion < 1) {
    database.createObjectStore(ITEMS, { keyPath: 'id' });
    database.createObjectStore(SESSION);
  }
}

/** Runs `step` while no other tab starts, reads or deletes a Session. */
async function withLock<T>(step: () => Promise<T>): Promise<T> {
  try {
    return await navigator.locks.request(LOCK, step);
  } catch (error) {
    throw asStorageError(error);
  }
}

function asStorageError(error: unknown): unknown {
  if (!(error instanceof DOMException)) return error;
  return error.name === 'SecurityError' ? new StorageBlocked() : new StorageError(error.name);
}

/** One transaction. Without a database it returns `undefined`, unless it may create one. */
async function inDatabase<T>(step: (rows: Rows) => Promise<T>, mayCreate = false): Promise<T | undefined> {
  try {
    const database = await open(mayCreate);
    if (database === undefined) return undefined;
    try {
      // `strict`: the change survives a power failure. Also for reading `readwrite`, so that the steps keep their order.
      const transaction = database.transaction([ITEMS, SESSION], 'readwrite', { durability: 'strict' });
      const completion = new Promise<void>((resolve, reject) => {
        transaction.oncomplete = () => resolve();
        transaction.onabort = () => reject(transaction.error ?? new StorageError());
      });
      const value = step(rowsIn(transaction)).catch((error: unknown) => {
        if (transaction.error === null) abort(transaction);
        throw error;
      });
      const [result] = await Promise.all([value, completion]);
      return result;
    } finally {
      database.close();
    }
  } catch (error) {
    throw asStorageError(error);
  }
}

function abort(transaction: IDBTransaction): void {
  try {
    transaction.abort();
  } catch {
    // It is over already.
  }
}

function open(mayCreate: boolean): Promise<IDBDatabase | undefined> {
  return new Promise((resolve, reject) => {
    let isMissing = false;
    const request = indexedDB.open(DATABASE_NAME, DATABASE_VERSION);
    request.onupgradeneeded = ({ oldVersion }) => {
      isMissing = oldVersion === 0 && !mayCreate;
      if (isMissing) request.transaction!.abort(); // so that no empty database stays
      else upgrade(request.result, oldVersion);
    };
    request.onsuccess = () => resolve(request.result);
    request.onerror = () => (isMissing ? resolve(undefined) : reject(request.error));
  });
}

function answerTo<T>(request: IDBRequest<T>): Promise<T> {
  return new Promise((resolve, reject) => {
    request.onsuccess = () => resolve(request.result);
    request.onerror = () => reject(request.error);
  });
}

function rowsIn(transaction: IDBTransaction): Rows {
  const items = transaction.objectStore(ITEMS);
  const session = transaction.objectStore(SESSION);
  return {
    token: () => answerTo<string | undefined>(session.get('token')),
    putToken: async (token) => void (await answerTo(session.put(token, 'token'))),
    deleteToken: () => answerTo(session.delete('token')),
    owner: () => answerTo<LocalOwner | undefined>(session.get('owner')),
    putOwner: async (owner) => void (await answerTo(session.put(owner, 'owner'))),
    item: (id) => answerTo<LocalItem | undefined>(items.get(id)),
    items: () => answerTo<LocalItem[]>(items.getAll()),
    putItem: async (item) => void (await answerTo(items.put(item))),
    deleteAll: async () => {
      await answerTo(items.clear());
      await answerTo(session.delete('owner'));
    },
  };
}
