import { Component, DestroyRef, computed, inject, input, linkedSignal, output, signal } from '@angular/core';
import { MatButton } from '@angular/material/button';

import { conflictKey, type ChecklistConflict } from '../logic/checklist-conflict.ts';
import type { Checklist, TextResult } from '../logic/checklists.ts';
import { texts } from '../texts/texts.ts';
import { Dialog } from './dialog.ts';
import { Items } from './items.ts';

interface Choice {
  text: string;
  details?: string[];
  /** Without it the choice deletes the whole Checklist. */
  decide?: () => Promise<TextResult>;
}

/** Shows the versions of one place; the User picks one and confirms. Works without a network. */
@Component({
  selector: 'app-conflict-dialog',
  imports: [Dialog, MatButton],
  template: `
    <app-dialog [heading]="question()" (closed)="closed.emit()">
      <!-- A screen reader also reads versions that arrive while the dialog is open. -->
      <div aria-live="polite">
        <p id="conflict-explanation">{{ explanation() }}</p>
        @if (choices().length > 0) {
          <div role="radiogroup" [attr.aria-label]="question()" aria-describedby="conflict-explanation">
            @for (choice of choices(); track $index) {
              <label>
                <input type="radio" name="conflict-choice" [checked]="$index === selectedIndex()"
                  [attr.aria-describedby]="choice.details ? 'conflict-details-' + $index : null" (change)="select($index)" />
                <span>{{ choice.text }}</span>
              </label>
              @if (choice.details; as details) {
                <ul role="list" [id]="'conflict-details-' + $index">
                  @for (detail of details; track $index) {
                    <li>{{ detail }}</li>
                  }
                </ul>
              }
            }
          </div>
        }
      </div>
      @if (problem(); as problem) {
        <p class="failure" role="alert">{{ problem === 'tooLarge' ? texts.textTooLarge : texts.notStored }}</p>
      }
      <button dialogAction matButton (click)="closed.emit()">{{ choices().length > 0 ? texts.conflictLater : texts.close }}</button>
      @if (choices().length > 0) {
        <button dialogAction matButton [disabled]="selectedIndex() === undefined" disabledInteractive (click)="apply()">
          {{ texts.conflictApply }}
        </button>
      }
    </app-dialog>
  `,
  styles: `
    label { align-items: center; cursor: pointer; display: flex; gap: 12px; min-height: var(--touch-target); }
    span, li { white-space: pre-wrap; }
    span { padding-block: 8px; }
    ul { font: var(--mat-sys-body-medium); list-style: none; margin: 0; padding-inline-start: 36px; }
  `,
})
export class ConflictDialog {
  readonly checklist = input.required<Checklist>();
  readonly conflict = input.required<ChecklistConflict>();
  readonly closed = output();
  /** The User decided to delete the whole Checklist. */
  readonly checklistDeleted = output();
  protected readonly texts = texts;
  /** Stays the same if a Sync brings nothing new to this place. */
  private readonly key = computed(() => conflictKey(this.conflict()));
  /** Other versions are another question: they take back the choice. */
  protected readonly selectedIndex = linkedSignal<string, number | undefined>({
    source: this.key,
    computation: () => undefined,
  });
  protected readonly problem = signal<'tooLarge' | 'notStored' | undefined>(undefined);
  protected readonly question = computed(() => {
    const conflict = this.conflict();
    switch (conflict.kind) {
      case 'texts':
        return conflict.entryId === null ? texts.conflictWhichTitle : texts.conflictWhichText;
      case 'deletion':
        return texts.conflictKeepOrDelete;
      case 'contents':
        return texts.conflictWhichVersion;
      case 'unreadable':
        return texts.itemConflict;
    }
  });
  protected readonly explanation = computed(() => {
    const conflict = this.conflict();
    switch (conflict.kind) {
      case 'texts':
      case 'contents':
        return texts.itemConflict;
      case 'deletion':
        return conflict.shown === null ? texts.conflictChecklistDeleted : texts.conflictEntryDeleted(conflict.shown);
      case 'unreadable':
        return texts.conflictUnreadable;
    }
  });
  protected readonly choices = computed((): Choice[] => {
    const { id, conflicts } = this.checklist();
    const conflict = this.conflict();
    const { entryId } = conflict;
    switch (conflict.kind) {
      case 'texts': {
        const all = [conflict.shown, ...conflict.others.map(({ text }) => text)].map((text) => ({
          text,
          decide: () => this.checklists.chooseText(id, conflict, text),
        }));
        const keepAll = { text: texts.conflictKeepAll, decide: () => this.checklists.keepAllTexts(id, conflict) };
        return entryId === null ? all : [...all, keepAll];
      }
      case 'deletion':
        return [
          { text: texts.conflictKeep, decide: () => this.checklists.keep(id, conflict) },
          entryId === null
            ? { text: texts.delete, ...(conflicts.length > 1 ? { details: [texts.checklistDeleteVersions] } : {}) }
            : { text: texts.delete, decide: () => this.checklists.deleteEntry(id, entryId, conflict) },
        ];
      case 'contents':
        return [conflict.shown, ...conflict.others].map((version) => ({
          text: version.title,
          details: version.entries.map(({ text, isChecked }) => (isChecked ? texts.conflictChecked(text) : text)),
          decide: () => this.checklists.chooseContent(id, conflict, version.id),
        }));
      case 'unreadable':
        return [];
    }
  });
  private readonly checklists = inject(Items).checklists;
  private readonly destroyRef = inject(DestroyRef);

  protected select(index: number): void {
    this.selectedIndex.set(index);
    this.problem.set(undefined);
  }

  protected async apply(): Promise<void> {
    const index = this.selectedIndex();
    const choice = index === undefined ? undefined : this.choices()[index];
    if (choice === undefined) return;
    if (choice.decide === undefined) {
      this.closed.emit();
      this.checklistDeleted.emit();
      return;
    }
    const result = await choice.decide();
    // The page removes the dialog as soon as it sees that the Conflict is gone.
    if (this.destroyRef.destroyed) return;
    if (result === 'saved') this.closed.emit();
    else if (result !== 'changedMeanwhile') this.problem.set(result); // otherwise the dialog already shows the new versions
  }
}
