import { Component, ElementRef, afterNextRender, inject, viewChild } from '@angular/core';
import { MatButton } from '@angular/material/button';

import { failureText, texts } from '../texts/texts.ts';
import { CodeField } from './code-field.ts';
import { Session } from './session.ts';

/** Replaces a lost passkey with a Recovery Code. Part of the sign-in. */
@Component({
  selector: 'app-recovery',
  imports: [CodeField, MatButton],
  template: `
    <h2 #heading tabindex="-1">{{ texts.recovery }}</h2>
    <p>{{ texts.recoveryText }}</p>
    <form (submit)="$event.preventDefault(); session.recover(codeField.code)">
      <app-code-field #codeField [label]="texts.recoveryCode" [command]="command" />
      <p>{{ texts.passkeyStorage }}</p>
      @if (session.failure(); as failure) {
        <p class="failure" role="alert">{{ failureText(failure) }}</p>
      }
      <button matButton="outlined" type="submit" [disabled]="session.isStarting()" disabledInteractive>
        {{ session.isStarting() ? texts.recoveryRunning : texts.recoveryStart }}
      </button>
    </form>
  `,
})
export class Recovery {
  protected readonly texts = texts;
  protected readonly failureText = failureText;
  protected readonly session = inject(Session);
  protected readonly command = `recovery-code "<${texts.recoveryCodeName}>"`;
  private readonly heading = viewChild.required<ElementRef<HTMLElement>>('heading');

  constructor() {
    afterNextRender(() => this.heading().nativeElement.focus()); // the button with the focus disappeared
  }
}
