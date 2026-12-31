import type { ChecklistConflict, ContentVersion } from '../src/logic/checklist-conflict.ts';
import { Checklists, checklistsIn, type Checklist } from '../src/logic/checklists.ts';
import { askCore } from '../src/logic/core-connection.ts';
import type { ItemStore } from '../src/logic/item-store.ts';
import { LocalItems } from '../src/logic/local-items.ts';
import { Sync, type SyncResult } from '../src/logic/sync.ts';

// This file runs in Node (node-device.ts) and in the browser (browser-device.ts).
/** One step of vertrag/two-devices.json, with the ID instead of the name of the Checklist, or a question of the test. */
export interface Step {
  action: string;
  checklist?: string;
  entry?: string;
  text?: string;
  steps?: number;
  request?: number;
  phase?: 'before_the_core' | 'after_the_core';
}

/** What differs between Node and the browser. */
export interface Host {
  /** The browser adds it itself. */
  coreAddress: string;
  /** Creates a Session with this token in the Core. */
  signIn(token: string): Promise<void>;
  /** The Items of the device, from now on in the Session with this token. */
  storeOf(token: string): Promise<ItemStore>;
  sessionEnded(token: string): Promise<void>;
}

const devices = new Map<string, WebDevice>();
const networkFetch = globalThis.fetch;
// The network of each device can fail at one request.
globalThis.fetch = (address, options) => {
  const token = new Headers(options?.headers).get('Authorization')?.replace('Bearer ', '');
  return devices.get(token!)!.throughNetwork(address as string, options);
};

/** The logic of the Web App in one tab. */
export class WebDevice {
  readonly items = new LocalItems({ transaction: (step) => this.store.transaction(step) });
  readonly checklists = new Checklists(this.items, () => {});
  private readonly sync = new Sync(this.items, {
    token: () => this.token,
    request: async (call, token) => {
      const answer = await askCore(call, token);
      if (!answer.ok && answer.failure.kind === 'sessionEnded') {
        this.token = undefined;
        await this.host.sessionEnded(token);
      }
      return answer;
    },
    exclusively: (sync) => sync(),
  });
  private readonly host: Host;
  private store!: ItemStore;
  private token: string | undefined;
  private requestCount = 0;
  private failing: { request: number; phase: string } | undefined;

  private constructor(host: Host) {
    this.host = host;
  }

  static async create(host: Host): Promise<WebDevice> {
    const device = new WebDevice(host);
    await device.signIn();
    return device;
  }

  private async signIn(): Promise<void> {
    const token = crypto.randomUUID();
    devices.set(token, this);
    await this.host.signIn(token);
    this.store = await this.host.storeOf(token);
    this.token = token;
  }

  async throughNetwork(address: string, options?: RequestInit): Promise<Response> {
    const phase = this.failing?.request === this.requestCount++ ? this.failing.phase : undefined;
    if (phase === 'before_the_core') throw new TypeError('no network');
    const response = await networkFetch(this.host.coreAddress + address, options);
    if (phase === 'after_the_core') {
      await response.arrayBuffer();
      throw new TypeError('the answer is lost');
    }
    return response;
  }

  run(): Promise<SyncResult> {
    return this.sync.run();
  }

  private async all(): Promise<Checklist[]> {
    return checklistsIn((await this.items.read()).items);
  }

  async checklist(id: string): Promise<Checklist | undefined> {
    return (await this.all()).find((checklist) => checklist.id === id);
  }

  /** Does the step and returns what a question asks for. */
  async perform({ action, checklist: id = '', entry, text = '', steps = 0, request = 0, phase }: Step): Promise<unknown> {
    const entryId = async () => (await this.checklist(id))!.entries.find((known) => known.text === entry)!.id;
    const saved = async (result: Promise<string>) => {
      if ((await result) !== 'saved') throw new Error(`${action}: ${await result}`);
    };
    /** The first Conflict of this kind at the entry, or without one at the title or the whole Checklist. */
    const conflict = async <Kind extends ChecklistConflict['kind']>(kind: Kind) => {
      const place = entry === undefined ? null : await entryId();
      const { conflicts } = (await this.checklist(id))!;
      return conflicts.find((open) => open.kind === kind && open.entryId === place) as Extract<ChecklistConflict, { kind: Kind }>;
    };
    switch (action) {
      case 'create':
        return this.checklists.create(text);
      case 'add':
        return saved(this.checklists.addEntries(id, [text]));
      case 'check':
        return saved(this.checklists.setChecked(id, await entryId(), true));
      case 'reset':
        return saved(this.checklists.resetChecks(id));
      case 'move':
        return saved(this.checklists.move(id, await entryId(), steps));
      case 'rename':
        return saved(this.checklists.rename(id, (await this.checklist(id))!.title, text));
      case 'change':
        return saved(this.checklists.changeText(id, await entryId(), entry!, text));
      case 'delete_entry':
        return saved(this.checklists.deleteEntry(id, await entryId()));
      case 'delete':
        return saved(this.checklists.delete(id, (await this.checklist(id))!.conflicts));
      case 'choose':
        return saved(this.checklists.chooseText(id, await conflict('texts'), text));
      case 'keep_all':
        return saved(this.checklists.keepAllTexts(id, await conflict('texts')));
      case 'keep':
        return saved(this.checklists.keep(id, await conflict('deletion')));
      case 'confirm_deletion':
        return saved(this.checklists.deleteEntry(id, await entryId(), await conflict('deletion')));
      case 'choose_version': {
        const contents = await conflict('contents');
        const chosen = contents.others.find(({ entries }) => entries.some((known) => known.text === text));
        if (text !== '' && chosen === undefined) throw new Error(`no version has ${text}`);
        return saved(this.checklists.chooseContent(id, contents, chosen?.id ?? null));
      }
      case 'sync': {
        const result = await this.run();
        if (result.kind !== 'done') throw new Error(`sync: ${JSON.stringify(result)}`);
        return;
      }
      case 'interrupted_sync': {
        this.requestCount = 0;
        this.failing = { request, phase: phase! };
        const result = await this.run();
        this.failing = undefined;
        const wasInterrupted = this.requestCount > request;
        if (wasInterrupted === (result.kind === 'done')) throw new Error(`interrupted_sync: ${JSON.stringify(result)}`);
        return wasInterrupted;
      }
      case 'sign_in_again': {
        const result = await this.run();
        if (result.kind !== 'noSession') throw new Error(`the Session is still there: ${JSON.stringify(result)}`);
        return this.signIn();
      }
      case 'state':
        return this.state(id);
      case 'content':
        return (await this.items.read()).items.find((item) => item.id === id)?.content;
      case 'counts': {
        const { items } = await this.items.read();
        return { waiting: items.filter(({ queue }) => queue.length > 0).length, checklists: checklistsIn(items).length };
      }
      default:
        throw new Error(`unknown action ${action}`);
    }
  }

  /** In the form of `expected`; `null` if there is no such Checklist. */
  private async state(id: string) {
    const checklist = await this.checklist(id);
    if (checklist === undefined) return null;
    return {
      ...shown(checklist),
      conflicts: checklist.conflicts.map((conflict) => ({
        entry: checklist.entries.find((entry) => entry.id === conflict.entryId)?.text ?? null,
        versions: versionsOf(conflict),
      })),
    };
  }
}

function versionsOf(conflict: ChecklistConflict): unknown[] {
  switch (conflict.kind) {
    case 'texts':
      return conflict.others.map(({ text }) => text);
    case 'deletion':
      return conflict.versionIds.map(() => null);
    case 'contents':
      return conflict.others.map(shown);
    case 'unreadable':
      throw new Error('an unreadable Conflict');
  }
}

const shown = ({ title, entries }: Omit<ContentVersion, 'id'>) => ({
  title,
  entries: entries.map(({ text, isChecked }) => `[${isChecked ? 'x' : ' '}] ${text}`),
});
