import { Component } from '@angular/core';

import { texts } from '../texts/texts.ts';
import { PageTitle } from './page-title.ts';

@Component({
  selector: 'app-today',
  imports: [PageTitle],
  template: `
    <h1 [appPageTitle]="texts.today">{{ texts.today }}</h1>
    <p>{{ texts.checklistsNotHereYet }}</p>
  `,
})
export class Today {
  protected readonly texts = texts;
}
