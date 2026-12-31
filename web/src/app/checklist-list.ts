import { Component, computed, inject, input } from '@angular/core';
import { MatButton } from '@angular/material/button';
import { RouterLink, RouterLinkActive } from '@angular/router';

import type { Checklist } from '../logic/checklists.ts';
import { failureText, texts } from '../texts/texts.ts';
import { ItemStateIcon } from './item-state-icon.ts';
import { Items } from './items.ts';

/** Until this tab has all Items: that they are loading, or why not. */
@Component({
  selector: 'app-items-loading',
  imports: [MatButton],
  template: `
    @if (failure(); as failure) {
      <p class="failure" role="alert">{{ failureText(failure) }}</p>
      <button matButton="outlined" (click)="items.requestSync()">{{ texts.tryAgain }}</button>
    } @else {
      <p role="status">{{ texts.checklistsLoading }}</p>
    }
  `,
})
export class ItemsLoading {
  protected readonly texts = texts;
  protected readonly failureText = failureText;
  protected readonly items = inject(Items);
  protected readonly failure = computed(() => {
    const { isRunning, result } = this.items.syncStatus();
    return !isRunning && result?.kind === 'failed' ? result.failure : undefined;
  });
}

/** Checklists as links, each with its progress and its state. */
@Component({
  selector: 'app-checklist-list',
  imports: [ItemStateIcon, RouterLink, RouterLinkActive],
  template: `
    <ul role="list">
      @for (checklist of checklists(); track checklist.id) {
        <li>
          <a [routerLink]="['/checklists', checklist.id]" routerLinkActive="current" ariaCurrentWhenActive="page">
            <div>
              @if (checklist.isReadable) {
                <span class="title">{{ checklist.title }}</span>
                <span class="progress">{{ texts.checklistProgress(checkedCount(checklist), checklist.entries.length) }}</span>
              } @else {
                {{ texts.checklistUnreadable }}
              }
            </div>
            <app-item-state-icon [isWaiting]="checklist.isWaiting" [hasConflict]="checklist.conflicts.length > 0" />
          </a>
        </li>
      }
    </ul>
  `,
  styles: `
    /* The texts begin at the edge of the page, the space around the links outside of it. */
    ul { list-style: none; margin: 0 0 0 -8px; padding: 0; }
    a {
      align-items: center;
      border-radius: 8px;
      box-sizing: border-box;
      color: inherit;
      display: flex;
      min-height: var(--touch-target);
      padding-block: 8px;
      padding-inline-start: 8px;
      text-decoration: none;
    }
    div { flex: 1; min-width: 0; padding-inline-end: 8px; }
    a:hover .title, a.current .title { text-decoration: underline; }
    a.current .title { color: var(--mat-sys-primary); }
    a:focus-visible { outline: 2px solid var(--mat-sys-primary); outline-offset: -2px; }
    .title { display: block; font: var(--mat-sys-title-medium); }
    .progress { font: var(--mat-sys-body-medium); }
  `,
})
export class ChecklistList {
  readonly checklists = input.required<Checklist[]>();
  protected readonly texts = texts;

  protected checkedCount({ entries }: Checklist): number {
    return entries.filter(({ isChecked }) => isChecked).length;
  }
}
