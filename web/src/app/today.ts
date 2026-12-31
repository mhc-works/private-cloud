import { Component, computed, inject } from '@angular/core';

import { texts } from '../texts/texts.ts';
import { ChecklistList } from './checklist-list.ts';
import { ItemsLoading } from './items-loading.ts';
import { Items } from './items.ts';
import { PageTitle } from './page-title.ts';
import { SyncStatusIcon } from './sync-status-icon.ts';

const RECENT_COUNT = 5;

/** The start of the Web App: the Items edited last. */
@Component({
  selector: 'app-today',
  imports: [ChecklistList, ItemsLoading, PageTitle, SyncStatusIcon],
  template: `
    <div class="heading">
      <h1 [appPageTitle]="texts.today">{{ texts.today }}</h1>
      <app-sync-status-icon />
    </div>
    @if (!items.areLoaded()) {
      <app-items-loading />
    } @else if (recent().length === 0) {
      <p>{{ texts.todayEmpty }}</p>
    } @else {
      <h2>{{ texts.todayRecent }}</h2>
      <app-checklist-list [checklists]="recent()" />
    }
  `,
  styles: `:host { display: block; max-width: 640px; }`,
})
export class Today {
  protected readonly texts = texts;
  protected readonly items = inject(Items);
  protected readonly recent = computed(() => this.items.allChecklists().slice(0, RECENT_COUNT));
}
