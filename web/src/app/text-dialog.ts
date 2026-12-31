import { CdkTextareaAutosize } from '@angular/cdk/text-field';
import { Component, OnInit, computed, inject, input, output, signal } from '@angular/core';
import { MatButton } from '@angular/material/button';
import { MatFormField, MatLabel } from '@angular/material/form-field';
import { MatInput } from '@angular/material/input';

import type { TextResult } from '../logic/checklists.ts';
import { texts } from '../texts/texts.ts';
import { Dialog } from './dialog.ts';
import { Items } from './items.ts';

/** Enter without Shift, and not the one that ends a composition, for example of Japanese characters. */
export function isPlainEnter(event: Event): boolean {
  const COMPOSITION_KEY_CODE = 229; // Safari ends the composition before it reports the key
  return event instanceof KeyboardEvent && !event.shiftKey && !event.isComposing && event.keyCode !== COMPOSITION_KEY_CODE;
}

/**
 * Changes one text. `current` follows the Sync. `save` gets the text that the User saw, and the new one; if another device
 * changed it meanwhile, the dialog says so and stays open. A text that the User neither saved nor cancelled, because the
 * page changed, is there again when the dialog opens the next time.
 */
@Component({
  selector: 'app-text-dialog',
  imports: [CdkTextareaAutosize, Dialog, MatButton, MatFormField, MatInput, MatLabel],
  template: `
    <app-dialog [heading]="heading()" (closed)="close()">
      <mat-form-field appearance="outline" subscriptSizing="dynamic">
        <mat-label>{{ label() }}</mat-label>
        <textarea #field matInput autofocus cdkTextareaAutosize cdkAutosizeMaxRows="8" rows="1" autocomplete="off"
          [value]="draft().text" (input)="typed(field.value)" (keydown.enter)="enter($event)"></textarea>
      </mat-form-field>
      @if (problem(); as problem) {
        <p class="failure" role="alert">
          {{ problem === 'changedMeanwhile' ? texts.textChangedMeanwhile(current()) : problem === 'tooLarge' ? texts.textTooLarge : texts.notStored }}
        </p>
      }
      @if (canDelete()) {
        <button dialogAction matButton (click)="close(); deleted.emit()">{{ texts.delete }}</button>
      }
      <button dialogAction matButton (click)="close()">{{ texts.cancel }}</button>
      <button dialogAction matButton [disabled]="!canSave()" (click)="saveText()">{{ texts.save }}</button>
    </app-dialog>
  `,
})
export class TextDialog implements OnInit {
  readonly heading = input.required<string>();
  readonly label = input.required<string>();
  readonly current = input('');
  /** The place of the text, for example the ID of the entry. */
  readonly draftKey = input.required<string>();
  readonly save = input.required<(seen: string, text: string) => Promise<TextResult>>();
  readonly canDelete = input(false);
  readonly closed = output();
  readonly deleted = output();
  protected readonly texts = texts;
  protected readonly draft = signal({ seen: '', text: '' });
  protected readonly problem = signal<Exclude<TextResult, 'saved'> | undefined>(undefined);
  private readonly isSaving = signal(false);
  protected readonly canSave = computed(() => !this.isSaving() && this.draft().text.trim() !== '');
  private readonly drafts = inject(Items).drafts;

  ngOnInit(): void {
    this.draft.set(this.drafts.get(this.draftKey()) ?? { seen: this.current(), text: this.current() });
  }

  protected typed(text: string): void {
    this.draft.update((draft) => ({ ...draft, text }));
    this.drafts.set(this.draftKey(), this.draft());
  }

  protected enter(event: Event): void {
    if (!isPlainEnter(event)) return;
    event.preventDefault();
    void this.saveText();
  }

  protected async saveText(): Promise<void> {
    if (!this.canSave()) return;
    this.isSaving.set(true);
    const { seen, text } = this.draft();
    // After the hint the User sees the other text, so the next attempt may replace it.
    const result = await this.save()(this.problem() === 'changedMeanwhile' ? this.current() : seen, text);
    this.isSaving.set(false);
    if (result === 'saved') this.close();
    else this.problem.set(result);
  }

  protected close(): void {
    this.drafts.delete(this.draftKey());
    this.closed.emit();
  }
}
