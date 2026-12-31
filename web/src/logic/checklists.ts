import type { Conflict } from '../api/generated/index.ts';
import { ChecklistContent, type ChecklistEntry } from './checklist-content.ts';
import { StorageError, type LocalItem } from './item-store.ts';
import { MAXIMUM_CONTENT_BYTES, sizeInBytes, type ItemState, type LocalItems } from './local-items.ts';

const MODULE = 'checklists';
const ITEM_TYPE = 'checklist';

/** A Checklist as the user interface shows it. */
export interface Checklist {
  id: string;
  title: string;
  /** In the stored order. */
  entries: ChecklistEntry[];
  /** The Core does not have the latest change yet. */
  isWaiting: boolean;
  /** Where the User has to decide between the versions of several devices. `entry_id` is `null` for title and Checklist. */
  conflicts: Conflict[];
  /** `false`: a newer version of the Web App wrote it. The User can only delete it. */
  isReadable: boolean;
}

/** What became of a text that the User typed. */
export type TextResult =
  | 'saved'
  /** The Sync brought something else before the User was done. Nothing was saved. */
  | 'changedMeanwhile'
  /** The Checklist would be larger than the Core allows. Nothing was saved. */
  | 'tooLarge'
  /** The browser could not store it, for example because its storage is full. */
  | 'notStored';

/** All Checklists, the one edited last first. */
export function checklistsIn(items: LocalItem[]): Checklist[] {
  return items
    .filter(({ module, itemType, deleted }) => module === MODULE && itemType === ITEM_TYPE && !deleted)
    .toSorted((one, other) => other.editedAt - one.editedAt)
    .map((item) => {
      const content = ChecklistContent.parse(item.encoding, item.content);
      const entries = content?.entries ?? [];
      return {
        id: item.id,
        title: content?.title ?? '',
        entries,
        isWaiting: item.queue.length > 0,
        conflicts: item.conflicts
          // An unreadable Checklist shows no entries, so the Conflict belongs to the whole of it.
          .map((conflict) => (content === undefined ? { ...conflict, entry_id: null } : conflict))
          // If the User already deleted an entry in this browser, the Core asks again if necessary.
          .filter(({ entry_id }) => entry_id === null || entries.some(({ id }) => id === entry_id)),
        isReadable: content !== undefined,
      };
    });
}

/** The Module Checklists in this browser. Every change applies at once and waits for the Sync; `onChange` asks for one. */
export class Checklists {
  private readonly items: LocalItems;
  private readonly onChange: () => void;

  constructor(items: LocalItems, onChange: () => void) {
    this.items = items;
    this.onChange = onChange;
  }

  /**
   * Returns the ID; `undefined` if the title is larger than the Core allows, or if the User just signed out. Fails with a
   * `StorageError`.
   */
  async create(title: string): Promise<string | undefined> {
    const content = ChecklistContent.empty(cleaned(title)).toString();
    if (sizeInBytes(content) > MAXIMUM_CONTENT_BYTES) return undefined;
    const id = await this.items.create(MODULE, ITEM_TYPE, ChecklistContent.ENCODING, content);
    this.onChange();
    return id;
  }

  /** `seen` is the title that the User changed. */
  rename(id: string, seen: string, title: string): Promise<TextResult> {
    return this.changeContent(id, (content) => (content.title === seen ? content.withTitle(cleaned(title)) : undefined));
  }

  /** Adds all of the entries or none. */
  addEntries(id: string, texts: string[]): Promise<TextResult> {
    return this.changeContent(id, (content) =>
      texts.reduce((changed, text) => changed.withEntry(crypto.randomUUID(), cleaned(text), Date.now()), content),
    );
  }

  /** `seen` is the text that the User changed. If another device deleted the entry meanwhile, the text becomes a new one. */
  changeText(id: string, entryId: string, seen: string, text: string): Promise<TextResult> {
    return this.changeContent(id, (content) => {
      const shown = content.entries.find((entry) => entry.id === entryId)?.text;
      if (shown === undefined) return content.withEntry(crypto.randomUUID(), cleaned(text), Date.now());
      return shown === seen ? content.withText(entryId, cleaned(text)) : undefined;
    });
  }

  setChecked(id: string, entryId: string, isChecked: boolean): Promise<TextResult> {
    return this.changeContent(id, (content) => content.withChecked(entryId, isChecked, Date.now()));
  }

  move(id: string, entryId: string, steps: number): Promise<TextResult> {
    return this.changeContent(id, (content) => content.moved(entryId, steps, Date.now()));
  }

  deleteEntry(id: string, entryId: string): Promise<TextResult> {
    return this.changeContent(id, (content) => content.without(entryId));
  }

  resetChecks(id: string): Promise<TextResult> {
    return this.changeContent(id, (content) => content.withoutChecks(Date.now()));
  }

  /** Also decides the `seen` Conflicts: their versions go with the Checklist. */
  delete(id: string, seen: Conflict[]): Promise<TextResult> {
    const versionIds = seen.flatMap(({ versions }) => versions.map((version) => version.id));
    return this.update(id, ({ encoding, content }) => ({ encoding, content, deleted: true }), versionIds);
  }

  private changeContent(id: string, change: (content: ChecklistContent) => ChecklistContent | undefined): Promise<TextResult> {
    return this.update(id, ({ encoding, content, deleted }) => {
      const parsed = ChecklistContent.parse(encoding, content);
      const result = parsed && change(parsed);
      return result && { encoding, content: result.toString(), deleted };
    });
  }

  /** `undefined` from `change` means that the Sync brought something else meanwhile. */
  private async update(
    id: string,
    change: (item: LocalItem) => ItemState | undefined,
    decidedVersionIds: string[] = [],
  ): Promise<TextResult> {
    let result = 'changedMeanwhile' as TextResult;
    try {
      await this.items.update(
        id,
        (item) => {
          const state = item.deleted ? undefined : change(item);
          if (state === undefined) return undefined;
          const size = sizeInBytes(state.content);
          const isTooLarge = size > MAXIMUM_CONTENT_BYTES && size > sizeInBytes(item.content);
          result = isTooLarge ? 'tooLarge' : 'saved';
          return isTooLarge ? undefined : state;
        },
        decidedVersionIds,
      );
    } catch (error) {
      if (error instanceof StorageError) return 'notStored';
      throw error;
    }
    if (result === 'saved') this.onChange();
    return result;
  }
}

/** JSON of half a character is unreadable for the Core. */
function cleaned(text: string): string {
  return text.trim().toWellFormed();
}
