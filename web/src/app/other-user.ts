import { Component, inject, input } from '@angular/core';
import { MatButton } from '@angular/material/button';

import type { OtherUser as Question } from '../logic/local-items.ts';
import { texts } from '../texts/texts.ts';
import { Items } from './items.ts';
import { PageTitle } from './page-title.ts';
import { Session } from './session.ts';

/** After an expired Session somebody else signed in, and there are still changes of the previous User. */
@Component({
  selector: 'app-other-user',
  imports: [MatButton, PageTitle],
  template: `
    <h1 [appPageTitle]="texts.otherUser">{{ texts.otherUser }}</h1>
    @if (question().successor; as successor) {
      <p>{{ texts.sameNameQuestion(question().count) }}</p>
      <button matButton="filled" (click)="items.takeOver(successor)">{{ texts.takeOver }}</button>
    } @else {
      <p>{{ texts.otherUserQuestion(question().count) }}</p>
    }
    <button matButton="outlined" (click)="items.deleteAndContinue()">{{ texts.deleteAndContinue }}</button>
    <button matButton (click)="session.signOut({ keepsItems: true })">{{ texts.signOut }}</button>
  `,
})
export class OtherUser {
  readonly question = input.required<Question>();
  protected readonly texts = texts;
  protected readonly items = inject(Items);
  protected readonly session = inject(Session);
}
