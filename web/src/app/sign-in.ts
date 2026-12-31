import { Component, inject, signal } from '@angular/core';
import { MatButton } from '@angular/material/button';

import { failureText, texts } from '../texts/texts.ts';
import { PageTitle } from './page-title.ts';
import { Session } from './session.ts';

@Component({
  selector: 'app-sign-in',
  imports: [MatButton, PageTitle],
  template: `
    <h1 [appPageTitle]="texts.signIn">{{ texts.signIn }}</h1>
    @if (session.failure(); as failure) {
      <p class="failure" role="alert">{{ failureText(failure) }}</p>
    }
    <p>{{ texts.signInText }}</p>
    <button matButton="filled" [disabled]="isRunning()" disabledInteractive (click)="signIn()">
      {{ isRunning() ? texts.signInRunning : texts.signInStart }}
    </button>
    <p>{{ texts.signInForeignComputer }}</p>
    <p>{{ texts.signInTabOnly }}</p>
  `,
})
export class SignIn {
  protected readonly texts = texts;
  protected readonly failureText = failureText;
  protected readonly session = inject(Session);
  protected readonly isRunning = signal(false);

  protected async signIn(): Promise<void> {
    if (this.isRunning()) return;
    this.isRunning.set(true);
    await this.session.signIn();
    this.isRunning.set(false);
  }
}
