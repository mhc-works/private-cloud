/** An entry of a Checklist. */
export interface ChecklistEntry {
  id: string;
  text: string;
  isChecked: boolean;
}

type JsonObject = { [field: string]: unknown };

// Not yet in the types of TypeScript. A raw number keeps the digits that another device wrote.
interface RawJson {
  parse(text: string, reviver: (key: string, value: unknown, context: { source: string }) => unknown): unknown;
  rawJSON(text: string): { rawJSON: string };
}
const { parse, rawJSON } = JSON as unknown as RawJson;

/**
 * The content of a Checklist (format: `PushedRevision.content` in the contract). A change returns a new content and keeps
 * every field that this version of the Web App does not know.
 */
export class ChecklistContent {
  static readonly ENCODING = 'json';

  private readonly json: JsonObject;
  private readonly storedEntries: JsonObject[];
  private readonly sortedEntries: JsonObject[];

  private constructor(json: JsonObject) {
    this.json = json;
    this.storedEntries = json['entries'] as JsonObject[];
    this.sortedEntries = this.storedEntries.toSorted(
      (one, other) => positionOf(one) - positionOf(other) || (textIn(one, 'id') < textIn(other, 'id') ? -1 : 1),
    );
  }

  static empty(title: string): ChecklistContent {
    return new ChecklistContent({ entries: [], title });
  }

  /** `undefined` if this version of the Web App cannot read the content; it must not change such an Item. */
  static parse(encoding: string, content: string): ChecklistContent | undefined {
    const json = parseJson(content);
    if (encoding !== ChecklistContent.ENCODING || !isObject(json) || !Array.isArray(json['entries'])) return undefined;
    const ids = json['entries'].map((entry) => (isObject(entry) ? entry['id'] : undefined));
    const isReadable = ids.every((id) => typeof id === 'string') && new Set(ids).size === ids.length;
    return isReadable ? new ChecklistContent(json) : undefined;
  }

  get title(): string {
    return textIn(this.json, 'title');
  }

  get entries(): ChecklistEntry[] {
    return this.sortedEntries.map((entry) => ({
      id: textIn(entry, 'id'),
      text: textIn(entry, 'text'),
      isChecked: volatileValue(entry, 'checked') === true,
    }));
  }

  toString(): string {
    return JSON.stringify(this.json);
  }

  withTitle(title: string): ChecklistContent {
    return new ChecklistContent({ ...this.json, title });
  }

  /** Adds an entry at the end. */
  withEntry(id: string, text: string, now: number): ChecklistContent {
    const [last] = this.sortedEntries.slice(-1);
    const entry = withVolatile({ id, text }, 'checked', false, now);
    return this.withEntries([
      ...this.storedEntries,
      withVolatile(entry, 'position', (last === undefined ? 0 : positionOf(last)) + 1, now),
    ]);
  }

  withText(entryId: string, text: string): ChecklistContent {
    return this.changeEntry(entryId, (entry) => ({ ...entry, text }));
  }

  withChecked(entryId: string, isChecked: boolean, now: number): ChecklistContent {
    return this.changeEntry(entryId, (entry) => withVolatile(entry, 'checked', isChecked, now));
  }

  /** One change of every check mark, with the same time. */
  withoutChecks(now: number): ChecklistContent {
    const changedAt = this.storedEntries.reduce((latest, entry) => Math.max(latest, timeOfChange(entry, 'checked', now)), now);
    return this.withEntries(this.storedEntries.map((entry) => withVolatile(entry, 'checked', false, changedAt)));
  }

  without(entryId: string): ChecklistContent {
    return this.withEntries(this.storedEntries.filter(({ id }) => id !== entryId));
  }

  /** Moves an entry by `steps` places. Only this entry changes, as long as there is a number between its new neighbors. */
  moved(entryId: string, steps: number, now: number): ChecklistContent {
    const from = this.sortedEntries.findIndex(({ id }) => id === entryId);
    const to = Math.min(Math.max(from + steps, 0), this.sortedEntries.length - 1);
    if (from < 0 || to === from) return this;
    const others = this.sortedEntries.toSpliced(from, 1);
    const before = to === 0 ? undefined : positionOf(others[to - 1]!);
    const after = to === others.length ? undefined : positionOf(others[to]!);
    const position = before === undefined ? after! - 1 : after === undefined ? before + 1 : (before + after) / 2;
    if ((before === undefined || before < position) && (after === undefined || position < after)) {
      return this.changeEntry(entryId, (entry) => withVolatile(entry, 'position', position, now));
    }
    const inNewOrder = others.toSpliced(to, 0, this.sortedEntries[from]!);
    return this.withEntries(inNewOrder.map((entry, index) => withVolatile(entry, 'position', index + 1, now)));
  }

  private changeEntry(entryId: string, change: (entry: JsonObject) => JsonObject): ChecklistContent {
    return this.withEntries(this.storedEntries.map((entry) => (entry['id'] === entryId ? change(entry) : entry)));
  }

  private withEntries(entries: JsonObject[]): ChecklistContent {
    return new ChecklistContent({ ...this.json, entries });
  }
}

/** `undefined` if it is no JSON, or nested too deeply: the Core does not check the content. */
export function parseJson(text: string): unknown {
  try {
    return parse(text, (_, value, { source }) =>
      typeof value === 'number' && JSON.stringify(value) !== source ? rawJSON(source) : value,
    );
  } catch {
    return undefined;
  }
}

function isObject(value: unknown): value is JsonObject {
  return typeof value === 'object' && value !== null && !Array.isArray(value);
}

function textIn(json: JsonObject, field: string): string {
  const value = json[field];
  return typeof value === 'string' ? value : '';
}

/** A field with `value` and `changed_at`. */
type VolatileField = 'checked' | 'position';

function volatileValue(entry: JsonObject, field: VolatileField, part = 'value'): unknown {
  const stored = entry[field];
  return isObject(stored) ? stored[part] : undefined;
}

function numberIn(entry: JsonObject, field: VolatileField, part?: string): number {
  const value = volatileValue(entry, field, part);
  if (typeof value === 'number') return value;
  return isObject(value) && typeof value['rawJSON'] === 'string' ? Number(value['rawJSON']) : 0;
}

function positionOf(entry: JsonObject): number {
  return numberIn(entry, 'position');
}

/** The User made this change after the previous one, even if the clock of this device is behind that of the other. */
function timeOfChange(entry: JsonObject, field: VolatileField, now: number): number {
  return Math.max(now, numberIn(entry, field, 'changed_at') + 1);
}

function withVolatile(entry: JsonObject, field: VolatileField, value: boolean | number, now: number): JsonObject {
  const previous = entry[field];
  return {
    ...entry,
    [field]: { ...(isObject(previous) ? previous : {}), value, changed_at: timeOfChange(entry, field, now) },
  };
}
