import { NgTemplateOutlet } from '@angular/common';
import { Component, ElementRef, Injector, afterNextRender, computed, effect, inject, input, signal } from '@angular/core';
import { MatButton, MatIconButton } from '@angular/material/button';
import { MatMenu, MatMenuItem, MatMenuTrigger } from '@angular/material/menu';
import { Router, RouterLink } from '@angular/router';

import type { ChecklistEntry } from '../logic/checklist-content.ts';
import type { TextResult } from '../logic/checklists.ts';
import { texts } from '../texts/texts.ts';
import { ItemsLoading } from './checklist-list.ts';
import { Confirmation } from './dialog.ts';
import { Icon } from './icon.ts';
import { ItemStateIcon } from './item-state-icon.ts';
import { Items } from './items.ts';
import { NewEntry } from './new-entry.ts';
import { PageTitle } from './page-title.ts';
import { TextDialog } from './text-dialog.ts';

const entrySelector = (id: string) => `[data-entry="${CSS.escape(id)}"]`;

/** One Checklist. The answer for a foreign ID is the same as for one that never existed. */
@Component({
  selector: 'app-checklist-detail',
  imports: [
    Confirmation, Icon, ItemStateIcon, ItemsLoading, MatButton, MatIconButton, MatMenu, MatMenuItem, MatMenuTrigger, NewEntry,
    NgTemplateOutlet, PageTitle, RouterLink, TextDialog,
  ],
  templateUrl: './checklist-detail.html',
  styleUrl: './checklist-detail.scss',
})
export class ChecklistDetail {
  readonly id = input.required<string>();
  protected readonly texts = texts;
  protected readonly items = inject(Items);
  protected readonly checklist = computed(() => this.items.allChecklists().find(({ id }) => id === this.id()));
  protected readonly openEntries = computed(() => this.entries().filter(({ isChecked }) => !isChecked));
  protected readonly checkedEntries = computed(() => this.entries().filter(({ isChecked }) => isChecked));
  /** In the stored order: an entry returns to its place there when the User removes its check mark. */
  protected readonly entries = computed(() => this.checklist()?.entries ?? []);
  protected readonly isReordering = signal(false);
  protected readonly dialog = signal<'rename' | 'reset' | 'delete' | 'entry' | undefined>(undefined);
  /** Of the dialog `entry`. */
  protected readonly editedEntryId = signal('');
  /** If another device deletes the entry meanwhile, the typed text stays and becomes a new entry. */
  protected readonly editedText = computed(() => this.entries().find(({ id }) => id === this.editedEntryId())?.text ?? '');
  protected readonly hasOpenTitle = computed(() => this.checklist()?.conflicts.some(({ entry_id }) => entry_id === null) === true);
  protected readonly deleteQuestion = computed(() => {
    const checklist = this.checklist()!;
    const question = checklist.isReadable ? texts.checklistDeleteQuestion(checklist.title) : texts.checklistDeleteUnreadableQuestion;
    return checklist.conflicts.length > 0 ? `${question} ${texts.checklistDeleteVersions}` : question;
  });
  /** What just happened, for a screen reader. */
  protected readonly announcement = signal('');
  /** The last change without a text, for example a check mark. */
  protected readonly isNotStored = signal(false);
  private readonly router = inject(Router);
  private readonly injector = inject(Injector);
  private readonly page = inject<ElementRef<HTMLElement>>(ElementRef).nativeElement;

  constructor() {
    effect(() => {
      if (this.checklist()) this.isNotStored.set(false); // a later change is stored
    });
  }

  protected hasConflict(entry: ChecklistEntry): boolean {
    return this.checklist()!.conflicts.some(({ entry_id }) => entry_id === entry.id);
  }

  protected readonly rename = (seen: string, title: string): Promise<TextResult> =>
    this.items.checklists.rename(this.id(), seen, title);

  protected readonly changeText = (seen: string, text: string): Promise<TextResult> =>
    this.items.checklists.changeText(this.id(), this.editedEntryId(), seen, text);

  protected edit(entry: ChecklistEntry): void {
    this.editedEntryId.set(entry.id);
    this.dialog.set('entry');
  }

  protected closeDialog(): void {
    this.dialog.set(undefined);
    // The menu from which it opened is gone.
    this.afterRender(() => {
      if (document.activeElement === document.body) this.focusOn('.more', 'h1');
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

  protected added(count: number): void {
    this.announcement.set(texts.entriesAdded(count));
    this.afterRender(() => this.page.querySelector('.open li:last-child')?.scrollIntoView({ block: 'nearest' }));
  }

  private async isStored(change: Promise<TextResult>): Promise<boolean> {
    this.isNotStored.set((await change) === 'notStored');
    return !this.isNotStored();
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
