import { Component, inject } from '@angular/core';

import { texts } from '../texts/texts.ts';
import { Session } from './session.ts';

/** Whether the next Session stays in the browser. Off at every start, for computers of somebody else. */
@Component({
  selector: 'app-remember-me',
  template: `
    <label>
      <input #box type="checkbox" autocomplete="off" aria-describedby="remember-me-text" [checked]="session.remembersNext()"
        [disabled]="session.isStarting()" (change)="session.remembersNext.set(box.checked)" />
      {{ texts.rememberMe }}
    </label>
    <p id="remember-me-text">{{ texts.rememberMeText }}</p>
  `,
  styles: `
    label { align-items: center; cursor: pointer; display: flex; gap: 12px; min-height: var(--touch-target); }
    p { margin-block-start: 0; }
  `,
})
export class RememberMe {
  protected readonly texts = texts;
  protected readonly session = inject(Session);
}
