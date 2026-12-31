import { Component, inject, signal } from '@angular/core';
import { MatButton } from '@angular/material/button';

import { failureText, texts } from '../texts/texts.ts';
import { PageTitle } from './page-title.ts';
import { Recovery } from './recovery.ts';
import { RememberMe } from './remember-me.ts';
import { Session } from './session.ts';

/** Sign-in with an existing passkey, or with a Recovery Code if the passkey is lost. */
@Component({
  selector: 'app-sign-in',
  imports: [MatButton, PageTitle, Recovery, RememberMe],
  template: `
    <h1 [appPageTitle]="texts.signIn">{{ texts.signIn }}</h1>
    @if (!isRecovering() && session.failure(); as failure) {
      <p class="failure" role="alert">{{ failureText(failure) }}</p>
    }
    <p>{{ texts.signInText }}</p>
    <app-remember-me />
    <button matButton="filled" [disabled]="session.isStarting()" disabledInteractive (click)="signIn()">
      {{ session.isStarting() && !isRecovering() ? texts.signInRunning : texts.signInStart }}
    </button>
    <p>{{ texts.signInForeignComputer }}</p>
    @if (isRecovering()) {
      <app-recovery />
    } @else {
      <button matButton [disabled]="session.isStarting()" disabledInteractive (click)="openRecovery()">{{ texts.recoveryOpen }}</button>
    }
  `,
})
export class SignIn {
  protected readonly texts = texts;
  protected readonly failureText = failureText;
  protected readonly session = inject(Session);
  protected readonly isRecovering = signal(false);

  protected signIn(): void {
    if (this.session.isStarting()) return;
    this.isRecovering.set(false);
    void this.session.signIn();
  }

  protected openRecovery(): void {
    if (this.session.isStarting()) return;
    this.session.failure.set(undefined);
    this.isRecovering.set(true);
  }
}
