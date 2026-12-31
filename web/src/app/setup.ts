import { Component, inject, output } from '@angular/core';
import { MatButton } from '@angular/material/button';
import { MatFormField, MatHint, MatLabel } from '@angular/material/form-field';
import { MatInput } from '@angular/material/input';

import { failureText, texts } from '../texts/texts.ts';
import { CodeField } from './code-field.ts';
import { PageTitle } from './page-title.ts';
import { RememberMe } from './remember-me.ts';
import { Session } from './session.ts';

/** Creates the first User of a fresh Core, who becomes Admin. */
@Component({
  selector: 'app-setup',
  imports: [CodeField, MatButton, MatFormField, MatHint, MatInput, MatLabel, PageTitle, RememberMe],
  template: `
    <h1 [appPageTitle]="texts.setup">{{ texts.setup }}</h1>
    <p>{{ texts.setupText }}</p>
    <form (submit)="$event.preventDefault(); setUp(name.value, codeField.code)">
      <mat-form-field appearance="outline" subscriptSizing="dynamic">
        <mat-label>{{ texts.setupName }}</mat-label>
        <input #name matInput autocomplete="off" spellcheck="false" [readonly]="session.isStarting()" />
        <mat-hint>{{ texts.setupNameHelp }}</mat-hint>
      </mat-form-field>
      <app-code-field #codeField [label]="texts.setupCode" command="setup-code" />
      <p>{{ texts.passkeyStorage }}</p>
      <app-remember-me />
      @if (session.failure(); as failure) {
        <p class="failure" role="alert">{{ failureText(failure) }}</p>
      }
      <button matButton="filled" type="submit" [disabled]="session.isStarting()" disabledInteractive>
        {{ session.isStarting() ? texts.setupRunning : texts.setupStart }}
      </button>
    </form>
  `,
})
export class Setup {
  protected readonly texts = texts;
  protected readonly failureText = failureText;
  protected readonly session = inject(Session);
  readonly failed = output();

  protected async setUp(name: string, code: string): Promise<void> {
    await this.session.setUp(name, code);
    if (this.session.failure()) this.failed.emit();
  }
}
