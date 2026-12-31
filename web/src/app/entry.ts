import { Component, inject, signal } from '@angular/core';
import { MatButton } from '@angular/material/button';

import { ErrorCode, SetupStatus } from '../api/generated/index.ts';
import { askCore } from '../logic/core-connection.ts';
import type { Failure } from '../logic/failure.ts';
import { failureText, texts } from '../texts/texts.ts';
import { PageTitle } from './page-title.ts';
import { Session } from './session.ts';
import { Setup } from './setup.ts';
import { SignIn } from './sign-in.ts';

/** The page without a Session: the Setup if the Core has no User yet, otherwise the sign-in. */
@Component({
  selector: 'app-entry',
  imports: [MatButton, PageTitle, Setup, SignIn],
  template: `
    @if (session.hasUser()) {
      <app-sign-in />
    } @else if (isSetupOpen()) {
      <!-- Another device may have completed the Setup, or the answer got lost. -->
      <app-setup (failed)="checkCore()" />
    } @else if (failure(); as failure) {
      <h1 [appPageTitle]="texts.coreNotReady">{{ texts.coreNotReady }}</h1>
      <p class="failure" role="alert">{{ failureText(failure) }}</p>
      <button matButton="outlined" (click)="checkCore()">{{ texts.tryAgain }}</button>
    } @else {
      <h1 [appPageTitle]="texts.coreChecking">{{ texts.coreChecking }}</h1>
    }
  `,
})
export class Entry {
  protected readonly texts = texts;
  protected readonly failureText = failureText;
  protected readonly session = inject(Session);
  protected readonly isSetupOpen = signal(false);
  protected readonly failure = signal<Failure | undefined>(undefined);

  constructor() {
    if (!this.session.hasUser()) void this.checkCore();
  }

  protected async checkCore(): Promise<void> {
    this.failure.set(undefined);
    const status = await askCore((api) => api.getStatus());
    if (!status.ok) return this.failure.set(status.failure);
    switch (status.value.setup) {
      case SetupStatus.Open:
        return this.isSetupOpen.set(true);
      case SetupStatus.Completed:
        return this.session.hasUser.set(true);
      case SetupStatus.Unknown:
        return this.failure.set({ kind: 'rejected', code: ErrorCode.Unavailable });
    }
  }
}
