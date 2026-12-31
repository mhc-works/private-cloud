import { NgTemplateOutlet } from '@angular/common';
import { Component, ElementRef, Injector, afterNextRender, computed, effect, inject, input, signal, untracked } from '@angular/core';
import { MatButton, MatIconButton } from '@angular/material/button';
import { MatMenu, MatMenuItem, MatMenuTrigger } from '@angular/material/menu';
import { Router, RouterLink } from '@angular/router';

import type { ChecklistConflict } from '../logic/checklist-conflict.ts';
import type { ChecklistEntry } from '../logic/checklist-content.ts';
import type { TextResult } from '../logic/checklists.ts';
import { resultText, texts } from '../texts/texts.ts';
import { ConflictDialog } from './conflict-dialog.ts';
import { Confirmation } from './dialog.ts';
import { Icon } from './icon.ts';
import { ItemStateIcon } from './item-state-icon.ts';
import { ItemsLoading } from './items-loading.ts';
import { Items } from './items.ts';
import { NewEntry } from './new-entry.ts';
import { PageTitle } from './page-title.ts';
import { TextDialog } from './text-dialog.ts';

const entrySelector = (id: string) => `[data-entry="${CSS.escape(id)}"]`;

/** One Checklist. The answer for a foreign ID is the same as for one that never existed. */
@Component({
  selector: 'app-checklist-detail',
  imports: [
    ConflictDialog, Confirmation, Icon, ItemStateIcon, ItemsLoading, MatButton, MatIconButton, MatMenu, MatMenuItem, MatMenuTrigger,
    NewEntry, NgTemplateOutlet, PageTitle, RouterLink, TextDialog,
  ],
  templateUrl: './checklist-detail.html',
  styleUrl: './checklist-detail.scss',
})
export class ChecklistDetail {
  readonly id = input.required<string>();
  protected readonly texts = texts;
  protected readonly resultText = resultText;
  protected readonly items = inject(Items);
  protected readonly checklist = computed(() => this.items.allChecklists().find(({ id }) => id === this.id()));
  protected readonly openEntries = computed(() => this.entries().filter(({ isChecked }) => !isChecked));
  protected readonly checkedEntries = computed(() => this.entries().filter(({ isChecked }) => isChecked));
  /** In the stored order: an entry returns to its place there when the User removes its check mark. */
  protected readonly entries = computed(() => this.checklist()?.entries ?? []);
  protected readonly isReordering = signal(false);
  protected readonly dialog = signal<'rename' | 'reset' | 'delete' | 'entry' | 'conflict' | undefined>(undefined);
  /** Of the dialog `entry`. */
  protected readonly editedEntryId = signal('');
  /** If another device deletes the entry meanwhile, the typed text stays and becomes a new entry. */
  protected readonly editedText = computed(() => this.entries().find(({ id }) => id === this.editedEntryId())?.text ?? '');
  /** Of the dialog `conflict`; without an entry it is about the title or the whole Checklist. */
  private readonly decided = signal<{ entry?: ChecklistEntry | undefined; neighbor?: ChecklistEntry | undefined }>({});
  protected readonly conflict = computed(() => this.conflictAt(this.decided().entry?.id ?? null));
  protected readonly deleteQuestion = computed(() => {
    const checklist = this.checklist()!;
    const question = checklist.isReadable ? texts.checklistDeleteQuestion(checklist.title) : texts.checklistDeleteUnreadableQuestion;
    return checklist.conflicts.length > 0 ? `${question} ${texts.checklistDeleteVersions}` : question;
  });
  /** What just happened, for a screen reader. */
  protected readonly announcement = signal('');
  /** Of the last change without a text, for example a check mark. A new entry and every dialog start anew. */
  protected readonly result = signal<TextResult>('saved');
  private readonly router = inject(Router);
  private readonly injector = inject(Injector);
  private readonly page = inject<ElementRef<HTMLElement>>(ElementRef).nativeElement;

  constructor() {
    effect(() => {
      // Decided, perhaps on another device. Otherwise the next Conflict at this place would open the dialog by itself.
      if (this.dialog() === 'conflict' && this.conflict() === undefined) untracked(() => this.closeConflict());
    });
  }

  /** The next decision at an entry; `null` means the title and the whole Checklist. */
  protected conflictAt(entryId: string | null): ChecklistConflict | undefined {
    return this.checklist()?.conflicts.find((conflict) => conflict.entryId === entryId);
  }

  protected readonly rename = (seen: string, title: string): Promise<TextResult> =>
    this.items.checklists.rename(this.id(), seen, title);

  protected readonly changeText = (seen: string, text: string): Promise<TextResult> =>
    this.items.checklists.changeText(this.id(), this.editedEntryId(), seen, text);

  protected edit(entry: ChecklistEntry): void {
    this.editedEntryId.set(entry.id);
    this.dialog.set('entry');
  }

  protected decide(entry?: ChecklistEntry): void {
    this.decided.set({ entry, neighbor: entry && this.neighborOf(entry) });
    this.dialog.set('conflict');
  }

  protected closeConflict(): void {
    const { entry, neighbor } = this.decided();
    const isDeleted = entry !== undefined && this.checklist() !== undefined && !this.entries().some(({ id }) => id === entry.id);
    if (isDeleted) this.announcement.set(texts.entryDeleted(entry.text));
    this.closeDialog(...[entry, neighbor].filter((place) => place !== undefined).map(({ id }) => `${entrySelector(id)} button`));
  }

  /** The button or menu from which it opened can be gone. Then the first of the places gets the focus. */
  protected closeDialog(...places: string[]): void {
    this.result.set('saved');
    this.dialog.set(undefined);
    this.afterRender(() => {
      if (document.activeElement === document.body) this.focusOn(...places, '.more', 'h1');
    });
  }

  protected setReordering(isReordering: boolean): void {
    this.isReordering.set(isReordering);
    this.afterRender(() => this.focusOn('.more'));
  }

  /** The entry moves to the other part. The focus stays at the place, so that the User can check the next one. */
  protected async setChecked(entry: ChecklistEntry, box: HTMLInputElement): Promise<void> {
    const isChecked = box.checked;
    const neighbor = this.isReordering() ? entry : this.neighborOf(entry) ?? entry;
    const hadFocus = this.page.querySelector(entrySelector(entry.id))?.contains(document.activeElement);
    if (!(await this.isStored(this.items.checklists.setChecked(this.id(), entry.id, isChecked)))) {
      box.checked = !isChecked; // the binding did not change
      return;
    }
    this.announcement.set((isChecked ? texts.entryChecked : texts.entryUnchecked)(entry.text));
    if (hadFocus) this.afterRender(() => this.focusOn(`${entrySelector(neighbor.id)} input`));
  }

  protected async move(entry: ChecklistEntry, steps: 1 | -1): Promise<void> {
    const place = this.entries().findIndex(({ id }) => id === entry.id) + steps;
    if (place < 0 || place >= this.entries().length) return;
    if (!(await this.isStored(this.items.checklists.move(this.id(), entry.id, steps)))) return;
    this.announcement.set(texts.entryMoved(entry.text, place + 1, this.entries().length));
    // The browser drops the focus when the row moves.
    this.afterRender(() => this.focusOn(`${entrySelector(entry.id)} ${steps < 0 ? '.up' : '.down'}`));
  }

  protected async deleteEntry(): Promise<void> {
    const entry = this.entries().find(({ id }) => id === this.editedEntryId());
    if (entry === undefined) return;
    const neighbor = this.neighborOf(entry);
    if (!(await this.isStored(this.items.checklists.deleteEntry(this.id(), entry.id)))) return;
    this.announcement.set(texts.entryDeleted(entry.text));
    this.afterRender(() => this.focusOn(neighbor ? `${entrySelector(neighbor.id)} button` : 'h1', 'h1'));
  }

  protected async resetChecks(): Promise<void> {
    if (!(await this.isStored(this.items.checklists.resetChecks(this.id())))) return;
    this.announcement.set(texts.checklistResetDone);
  }

  protected async delete(): Promise<void> {
    if (!(await this.isStored(this.items.checklists.delete(this.id(), this.checklist()?.conflicts ?? [])))) return;
    this.items.drafts.delete(this.id());
    // The way back never leads to the page.
    await this.router.navigate(['/checklists'], { replaceUrl: true });
  }

  protected added(text: string): void {
    this.result.set('saved');
    this.announcement.set(texts.entryAdded(text));
    this.afterRender(() => this.page.querySelector('.open li:last-child')?.scrollIntoView({ block: 'nearest' }));
  }

  private async isStored(change: Promise<TextResult>): Promise<boolean> {
    this.result.set(await change);
    return this.result() === 'saved';
  }

  /** In the same part of the page. */
  private neighborOf(entry: ChecklistEntry): ChecklistEntry | undefined {
    const part = entry.isChecked ? this.checkedEntries() : this.openEntries();
    const index = part.findIndex(({ id }) => id === entry.id);
    return part[index + 1] ?? part[index - 1];
  }

  private afterRender(action: () => void): void {
    afterNextRender(action, { injector: this.injector });
  }

  private focusOn(...selectors: string[]): void {
    const elements = selectors.map((selector) => this.page.querySelector<HTMLElement>(selector));
    elements.find((element) => element !== null)?.focus();
  }
}
