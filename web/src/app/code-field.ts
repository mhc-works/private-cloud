import { Component, ElementRef, inject, input, viewChild } from '@angular/core';
import { MatFormField, MatHint, MatLabel } from '@angular/material/form-field';
import { MatInput } from '@angular/material/input';

import { texts } from '../texts/texts.ts';
import { Session } from './session.ts';

/**
 * The field for a code from the Pi. The code is only in the field, and the form is empty before the browser can keep the
 * page for "Back". Without a name and with autocomplete off, the browser does not offer to save it.
 */
@Component({
  selector: 'app-code-field',
  imports: [MatFormField, MatHint, MatInput, MatLabel],
  template: `
    <mat-form-field appearance="outline" subscriptSizing="dynamic">
      <mat-label>{{ label() }}</mat-label>
      <input #field matInput autocomplete="off" autocapitalize="characters" spellcheck="false" [readonly]="session.isStarting()" />
      <mat-hint>{{ texts.codeCommand }} <code>cd /opt/private-cloud/repo/deploy && sudo docker compose run --rm core_migrate {{ command() }}</code></mat-hint>
    </mat-form-field>
  `,
  host: { '(window:pagehide)': 'clear()' },
})
export class CodeField {
  readonly label = input.required<string>();
  /** The command of the Core that prints the code (core/src/command.rs) */
  readonly command = input.required<string>();
  protected readonly texts = texts;
  protected readonly session = inject(Session);
  private readonly field = viewChild.required<ElementRef<HTMLInputElement>>('field');

  get code(): string {
    return this.field().nativeElement.value;
  }

  protected clear(): void {
    this.field().nativeElement.form?.reset();
  }
}
