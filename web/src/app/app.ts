import { Component, effect, inject, signal } from '@angular/core';
import { NavigationEnd, Router, RouterLink, RouterLinkActive, RouterOutlet } from '@angular/router';

import { texts } from '../texts/texts.ts';
import { Entry } from './entry.ts';
import { Icon, type IconName } from './icon.ts';
import { Items } from './items.ts';
import { OtherUser } from './other-user.ts';
import { SessionData } from './session-data.ts';
import { Session } from './session.ts';

interface Area {
  /** Of its start */
  address: string;
  icon: IconName;
  name: string;
}

const AREAS: Area[] = [
  { address: '/today', icon: 'today', name: texts.today },
  { address: '/checklists', icon: 'checklists', name: texts.checklists },
];

/**
 * Without a Session every address shows the Setup or the sign-in and stays as it is, so afterwards the User is at the
 * target. No address is ever passed on, so none can lead out of the Web App.
 */
@Component({
  selector: 'app-root',
  imports: [Entry, Icon, OtherUser, RouterLink, RouterLinkActive, RouterOutlet],
  templateUrl: './app.html',
  styleUrl: './app.scss',
})
export class App {
  protected readonly texts = texts;
  protected readonly areas = AREAS;
  protected readonly session = inject(Session);
  protected readonly data = inject(SessionData);
  protected readonly items = inject(Items);
  /** The current address and, for each area by its start, the last one in it. */
  private readonly visited = signal<{ current: string; last: Record<string, string> }>({ current: '', last: {} });

  constructor() {
    inject(Router).events.subscribe((event) => {
      if (!(event instanceof NavigationEnd)) return;
      const current = event.urlAfterRedirects;
      const area = AREAS.find(({ address }) => isIn(address, current));
      this.visited.update(({ last }) => ({ current, last: area ? { ...last, [area.address]: current } : last }));
    });
    effect(() => {
      if (!this.session.isActive()) this.visited.update((visited) => ({ ...visited, last: {} }));
    });
  }

  /** Another area opens where the User left it, the current one at its start (docs/design.md, Navigation). */
  protected addressOf({ address }: Area): string {
    const { current, last } = this.visited();
    return isIn(address, current) ? address : (last[address] ?? address);
  }
}

function isIn(start: string, address: string): boolean {
  return address === start || address.startsWith(`${start}/`);
}
