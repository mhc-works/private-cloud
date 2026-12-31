import type { Conflict, ConflictVersion } from '../api/generated/index.ts';
import { ChecklistContent, parseJson, type ChecklistEntry } from './checklist-content.ts';

interface Place {
  /** `null` for the title and the whole Checklist. */
  entryId: string | null;
  /** What the User sees with this Conflict and therefore decides on. */
  versionIds: string[];
}

/** Devices wrote different texts for the title or an entry. */
export interface TextsConflict extends Place {
  kind: 'texts';
  shown: string;
  others: { id: string; text: string }[];
}

/** One device deleted what another one changed: the entry with the text `shown`, or the whole Checklist (`null`). */
export interface DeletionConflict extends Place {
  kind: 'deletion';
  shown: string | null;
}

/** The Core could not merge the Checklist, for example because it would become too large. */
export interface ContentsConflict extends Place {
  kind: 'contents';
  shown: ContentVersion;
  others: ContentVersion[];
}

/** Only a newer version of the Web App can show the versions. */
export interface UnreadableConflict extends Place {
  kind: 'unreadable';
}

/** `id` is `null` for what the Checklist shows. */
export interface ContentVersion {
  id: string | null;
  title: string;
  entries: ChecklistEntry[];
}

/** A place of a Checklist at which the User has to decide. The Core keeps all versions until then. */
export type ChecklistConflict = TextsConflict | DeletionConflict | ContentsConflict | UnreadableConflict;

/**
 * The open Conflicts of a Checklist, those of the title and the whole Checklist first. The texts of an entry come before its
 * deletion, so that the User knows them before deleting. `content` is `undefined` if this version of the Web App cannot
 * read it.
 */
export function checklistConflicts(content: ChecklistContent | undefined, conflicts: Conflict[]): ChecklistConflict[] {
  if (conflicts.length === 0) return [];
  const entries = new Map(content?.entries.map((entry) => [entry.id, entry]));
  return (
    conflicts
      // If the User already deleted an entry in this browser, the Core asks again if necessary.
      .filter(({ entry_id }) => content === undefined || entry_id === null || entries.has(entry_id))
      .flatMap((conflict) =>
        [false, true].map((isDeletion) => ({
          ...conflict,
          isDeletion,
          versions: conflict.versions.filter((version) => (version.content === null) === isDeletion),
        })),
      )
      .filter(({ versions }) => versions.length > 0)
      .toSorted((one, other) => orderOf(one) - orderOf(other))
      .map(({ entry_id: entryId, field, isDeletion, versions }): ChecklistConflict => {
        const place = { entryId, versionIds: versions.map(({ id }) => id) };
        const entry = entryId === null ? undefined : entries.get(entryId);
        if (field === null && isDeletion && (entryId === null || entry)) {
          return { ...place, kind: 'deletion', shown: entry?.text ?? null };
        }
        if (content && field === null && entryId === null) {
          const others = allOrNothing(versions.map(contentIn));
          const shown = { id: null, title: content.title, entries: content.entries };
          if (others) return { ...place, kind: 'contents', shown, others };
        }
        if (content && field === (entry ? 'text' : 'title')) {
          const others = allOrNothing(versions.map(textIn));
          if (others) return { ...place, kind: 'texts', shown: entry?.text ?? content.title, others };
        }
        // An unreadable Checklist shows no entries, so this belongs to the whole of it.
        return { ...place, kind: 'unreadable', entryId: content ? entryId : null };
      })
  );
}

function orderOf({ entry_id, field, isDeletion }: { entry_id: string | null; field: string | null; isDeletion: boolean }): number {
  return (entry_id === null ? 0 : 4) + (field === null ? 2 : 0) + (isDeletion ? 1 : 0);
}

function allOrNothing<T>(versions: (T | undefined)[]): T[] | undefined {
  const readable = versions.filter((version) => version !== undefined);
  return readable.length === versions.length ? readable : undefined;
}

function textIn({ id, content }: ConflictVersion): { id: string; text: string } | undefined {
  const text = content === null ? undefined : parseJson(content);
  return typeof text === 'string' ? { id, text } : undefined;
}

function contentIn({ id, encoding, content }: ConflictVersion): ContentVersion | undefined {
  const parsed = content === null ? undefined : ChecklistContent.parse(encoding, content);
  return parsed && { id, title: parsed.title, entries: parsed.entries };
}

/** Two Conflicts with the same key are the same question: the User sees the same with them. */
export function conflictKey(conflict: ChecklistConflict): string {
  return JSON.stringify(conflict);
}
