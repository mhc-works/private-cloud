import { Component, inject } from '@angular/core';
import { RouterLink, RouterLinkActive, RouterOutlet } from '@angular/router';

import { texts } from '../texts/texts.ts';
import { Entry } from './entry.ts';
import { Icon, type IconName } from './icon.ts';
import { Session } from './session.ts';

const AREAS: { address: string; icon: IconName; name: string }[] = [
  { address: '/today', icon: 'today', name: texts.today },
  { address: '/checklists', icon: 'checklists', name: texts.checklists },
];

/**
 * Without a Session every address shows the Setup or the sign-in and stays as it is, so afterwards the User is at the target. No address
 * is ever passed on, so none can lead out of the Web App.
 */
@Component({
  selector: 'app-root',
  imports: [Entry, Icon, RouterLink, RouterLinkActive, RouterOutlet],
  templateUrl: './app.html',
  styleUrl: './app.scss',
})
export class App {
  protected readonly texts = texts;
  protected readonly areas = AREAS;
  protected readonly session = inject(Session);
}
