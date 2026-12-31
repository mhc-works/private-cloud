import { Component, computed, inject, signal } from '@angular/core';
import { toSignal } from '@angular/core/rxjs-interop';
import { MatButton } from '@angular/material/button';
import { ActivatedRoute, Router } from '@angular/router';

import type { TextResult } from '../logic/checklists.ts';
import { StorageError } from '../logic/item-store.ts';
import { compareTexts, texts } from '../texts/texts.ts';
import { ChecklistDetail } from './checklist-detail.ts';
import { ChecklistList } from './checklist-list.ts';
import { ItemsLoading } from './items-loading.ts';
import { Items } from './items.ts';
import { PageTitle } from './page-title.ts';
import { SyncStatusIcon } from './sync-status-icon.ts';
import { TextDialog } from './text-dialog.ts';

/** The area Checklists: all of them by title, and the open one beside the list if both fit, otherwise instead of it. */
@Component({
  selector: 'app-checklists',
  imports: [ChecklistDetail, ChecklistList, ItemsLoading, MatButton, PageTitle, SyncStatusIcon, TextDialog],
  template: `
    <div class="columns" [class.with-detail]="openIds().length > 0">
      <section class="list" [attr.aria-label]="texts.checklists">
        <div class="heading">
          @if (openIds().length === 0) {
            <h1 [appPageTitle]="texts.checklists">{{ texts.checklists }}</h1>
          } @else {
            <h2>{{ texts.checklists }}</h2>
          }
          <app-sync-status-icon />
        </div>
        @if (items.areLoaded()) {
          <button matButton="filled" (click)="isCreating.set(true)">{{ texts.checklistNew }}</button>
          @if (sorted().length === 0) {
            <p>{{ texts.checklistsEmpty }}</p>
          }
          <app-checklist-list [checklists]="sorted()" />
        } @else {
          <app-items-loading />
        }
      </section>
      <!-- Another Checklist is another page: it starts anew. -->
      @for (id of openIds(); track id) {
        <app-checklist-detail [id]="id" />
      }
    </div>
    @if (isCreating()) {
      <app-text-dialog [heading]="texts.checklistNew" [label]="texts.checklistTitle" draftKey="new checklist"
        [save]="create" (closed)="isCreating.set(false)" />
    }
  `,
  styles: `
    :host { container-type: inline-size; display: block; }
    .list { max-width: 640px; }
    .with-detail .list { display: none; }
    app-checklist-list { display: block; margin-block-start: 8px; }

    /* Both fit, so from a window of 1024 px in any case. */
    @container (width >= 704px) {
      .with-detail { display: grid; gap: 32px; grid-template-columns: minmax(280px, 1fr) minmax(0, 2fr); }
      .with-detail .list {
        align-self: start;
        display: block;
        max-height: calc(100dvh - var(--header-height) - 32px);
        margin-inline-start: -8px;
        overflow-y: auto;
        padding-inline-start: 8px;
        position: sticky;
        top: calc(var(--header-height) + 16px);
      }
    }
  `,
})
export class Checklists {
  protected readonly texts = texts;
  protected readonly items = inject(Items);
  private readonly router = inject(Router);
  private readonly parameters = toSignal(inject(ActivatedRoute).paramMap, { requireSync: true });
  /** At most one. */
  protected readonly openIds = computed(() => [this.parameters().get('id')].filter((id) => id !== null));
  protected readonly sorted = computed(() =>
    this.items.allChecklists().toSorted((one, other) => compareTexts(one.title, other.title)),
  );
  protected readonly isCreating = signal(false);

  protected readonly create = async (_: string, title: string): Promise<TextResult> => {
    let id: string | undefined;
    try {
      id = await this.items.checklists.create(title);
    } catch (error) {
      if (error instanceof StorageError) return 'notStored';
      throw error;
    }
    if (id === undefined) return 'tooLarge';
    void this.router.navigate(['/checklists', id]);
    return 'saved';
  };
}
