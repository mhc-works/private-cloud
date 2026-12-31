import { Component } from '@angular/core';

import { texts } from '../texts/texts.ts';
import { PageTitle } from './page-title.ts';

@Component({
  selector: 'app-checklists',
  imports: [PageTitle],
  template: `
    <h1 [appPageTitle]="texts.checklists">{{ texts.checklists }}</h1>
    <p>{{ texts.checklistsNotHereYet }}</p>
  `,
})
export class Checklists {
  protected readonly texts = texts;
}
