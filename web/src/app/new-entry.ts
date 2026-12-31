import { CdkTextareaAutosize } from '@angular/cdk/text-field';
import { Component, ElementRef, OnInit, inject, input, output, signal, viewChild } from '@angular/core';
import { MatButton } from '@angular/material/button';
import { MatFormField, MatLabel } from '@angular/material/form-field';
import { MatInput } from '@angular/material/input';

import { texts } from '../texts/texts.ts';
import { Items } from './items.ts';
import { isPlainEnter } from './text-dialog.ts';

/** Keeps the focus after an entry, so that the User can type the next one. */
@Component({
  selector: 'app-new-entry',
  imports: [CdkTextareaAutosize, MatButton, MatFormField, MatInput, MatLabel],
  template: `
    @if (isTooLarge()) {
      <p class="failure" role="alert">{{ texts.textTooLarge }}</p>
    }
    <div class="row">
      <mat-form-field appearance="outline" subscriptSizing="dynamic">
        <mat-label>{{ texts.entryNew }}</mat-label>
        <textarea #field matInput cdkTextareaAutosize cdkAutosizeMaxRows="8" rows="1" autocomplete="off" enterkeyhint="next"
          [value]="text()" (input)="typed(field.value)" (keydown.enter)="enter($event)" (paste)="paste($event)"></textarea>
      </mat-form-field>
      <button matButton="filled" [disabled]="text().trim() === ''" disabledInteractive (click)="add([text()])">
        {{ texts.entryAdd }}
      </button>
    </div>
  `,
  styles: `
    .row { align-items: center; display: flex; gap: 12px; }
    button { flex: none; }
    mat-form-field { margin: 0; }
  `,
})
export class NewEntry implements OnInit {
  readonly checklistId = input.required<string>();
  /** How many entries. */
  readonly added = output<number>();
  protected readonly texts = texts;
  protected readonly text = signal('');
  protected readonly isTooLarge = signal(false);
  private readonly items = inject(Items);
  private readonly field = viewChild.required<ElementRef<HTMLTextAreaElement>>('field');

  ngOnInit(): void {
    this.text.set(this.items.drafts.get(this.checklistId())?.text ?? '');
  }

  protected typed(text: string): void {
    this.text.set(text);
    this.isTooLarge.set(false);
    this.items.drafts.set(this.checklistId(), { seen: '', text });
  }

  protected enter(event: Event): void {
    if (!isPlainEnter(event)) return;
    event.preventDefault();
    void this.add([this.text()]);
  }

  /** Each line of a pasted list becomes an entry. */
  protected paste(event: ClipboardEvent): void {
    const pasted = event.clipboardData?.getData('text/plain') ?? '';
    const { value, selectionStart, selectionEnd } = this.field().nativeElement;
    const lines = (value.slice(0, selectionStart) + pasted + value.slice(selectionEnd)).split(/\r\n|\r|\n/);
    if (pasted.trim().split(/[\r\n]/).length === 1) return;
    event.preventDefault();
    void this.add(lines);
  }

  protected async add(lines: string[]): Promise<void> {
    const entries = lines.filter((line) => line.trim() !== '');
    this.field().nativeElement.focus();
    if (entries.length === 0) return;
    this.show('');
    const result = await this.items.checklists.addEntries(this.checklistId(), entries);
    if (result === 'saved') return this.added.emit(entries.length);
    // The User may already type the next one.
    this.show([...entries, this.text()].filter((text) => text !== '').join('\n'));
    this.isTooLarge.set(result === 'tooLarge');
  }

  private show(text: string): void {
    // The binding does not notice a text that the User typed and added between two renderings.
    this.field().nativeElement.value = text;
    this.typed(text);
  }
}
