import {
  checklistConflicts, conflictKey, type ChecklistConflict, type ContentsConflict, type DeletionConflict, type TextsConflict,
} from './checklist-conflict.ts';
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
  /** Where the User has to decide between the versions of several devices. */
  conflicts: ChecklistConflict[];
  /** `false`: a newer version of the Web App wrote it. The User can only delete it. */
  isReadable: boolean;
}

/** What became of a text that the User typed, or of a decision. */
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
      return {
        id: item.id,
        title: content?.title ?? '',
        entries: content?.entries ?? [],
        isWaiting: item.queue.length > 0,
        conflicts: checklistConflicts(content, item.conflicts),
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

  /** With `conflict` this is the decision on it. */
  deleteEntry(id: string, entryId: string, conflict?: DeletionConflict): Promise<TextResult> {
    return this.changeContent(id, (content) => content.without(entryId), conflict);
  }

  resetChecks(id: string): Promise<TextResult> {
    return this.changeContent(id, (content) => content.withoutChecks(Date.now()));
  }

  /** Also decides the `seen` Conflicts: their versions go with the Checklist. */
  delete(id: string, seen: ChecklistConflict[]): Promise<TextResult> {
    const versionIds = seen.flatMap((conflict) => conflict.versionIds);
    return this.update(id, ({ encoding, content }) => ({ encoding, content, deleted: true }), versionIds);
  }

  // --- Decisions. A decision on a Conflict that changed since the User saw it is not saved. ---

  /** `text` is one of the texts of the `conflict`. */
  chooseText(id: string, conflict: TextsConflict, text: string): Promise<TextResult> {
    const { entryId } = conflict;
    return this.changeContent(
      id,
      (content) => (entryId === null ? content.withTitle(text) : content.withText(entryId, text)),
      conflict,
    );
  }

  /** Keeps the shown text of an entry; each other one becomes an entry below it. */
  keepAllTexts(id: string, conflict: TextsConflict): Promise<TextResult> {
    return this.changeContent(
      id,
      (content) => {
        const shownIndex = content.entries.findIndex((entry) => entry.id === conflict.entryId);
        return conflict.others.reduce((changed, other, otherIndex) => {
          // With the ID of the version two devices that both keep all texts create the same entry, not two.
          const isTaken = changed.entries.some((entry) => entry.id === other.id);
          const entryId = isTaken ? crypto.randomUUID() : other.id;
          const lastIndex = changed.entries.length; // of the new entry, before it moves up
          const steps = shownIndex + 1 + otherIndex - lastIndex;
          return changed.withEntry(entryId, other.text, Date.now()).moved(entryId, steps, Date.now());
        }, content);
      },
      conflict,
    );
  }

  keep(id: string, conflict: DeletionConflict): Promise<TextResult> {
    return this.decide(id, conflict, (item) => item);
  }

  /** `null` as `versionId` keeps the shown content. */
  chooseContent(id: string, conflict: ContentsConflict, versionId: string | null): Promise<TextResult> {
    return this.decide(id, conflict, (item) => {
      if (versionId === null) return item;
      const chosen = item.conflicts.flatMap(({ versions }) => versions).find((version) => version.id === versionId);
      return chosen?.content == null ? undefined : { encoding: chosen.encoding, content: chosen.content, deleted: false };
    });
  }

  private changeContent(
    id: string,
    change: (content: ChecklistContent) => ChecklistContent | undefined,
    conflict?: ChecklistConflict,
  ): Promise<TextResult> {
    const changeItem = ({ encoding, content, deleted }: LocalItem): ItemState | undefined => {
      const parsed = ChecklistContent.parse(encoding, content);
      const result = parsed && change(parsed);
      return result && { encoding, content: result.toString(), deleted };
    };
    return conflict ? this.decide(id, conflict, changeItem) : this.update(id, changeItem);
  }

  private decide(
    id: string,
    conflict: ChecklistConflict,
    change: (item: LocalItem) => ItemState | undefined,
  ): Promise<TextResult> {
    const decide = (item: LocalItem): ItemState | undefined => {
      const open = checklistConflicts(ChecklistContent.parse(item.encoding, item.content), item.conflicts);
      return open.some((known) => conflictKey(known) === conflictKey(conflict)) ? change(item) : undefined;
    };
    return this.update(id, decide, conflict.versionIds);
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
