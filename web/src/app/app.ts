import { Component, inject } from '@angular/core';
import { RouterLink, RouterLinkActive, RouterOutlet } from '@angular/router';

import { texts } from '../texts/texts.ts';
import { Icon, type IconName } from './icon.ts';
import { Session } from './session.ts';
import { SignIn } from './sign-in.ts';

const AREAS: { address: string; icon: IconName; name: string }[] = [
  { address: '/today', icon: 'today', name: texts.today },
  { address: '/checklists', icon: 'checklists', name: texts.checklists },
];

/**
 * Without a Session every address shows the sign-in and stays as it is, so afterwards the User is at the target. No address
 * is ever passed on, so none can lead out of the Web App.
 */
@Component({
  selector: 'app-root',
  imports: [Icon, RouterLink, RouterLinkActive, RouterOutlet, SignIn],
  templateUrl: './app.html',
  styleUrl: './app.scss',
})
export class App {
  protected readonly texts = texts;
  protected readonly areas = AREAS;
  protected readonly session = inject(Session);
}
