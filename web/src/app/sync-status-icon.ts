import { Component, computed, inject, signal } from '@angular/core';
import { MatButton, MatIconButton } from '@angular/material/button';

import { failureText, texts } from '../texts/texts.ts';
import { Dialog } from './dialog.ts';
import { Icon } from './icon.ts';
import { Items } from './items.ts';

/** The state of the Sync as a small cloud: the color and also the sign in it change. A click explains it. */
@Component({
  selector: 'app-sync-status-icon',
  imports: [Dialog, Icon, MatButton, MatIconButton],
  template: `
    <button matIconButton [attr.aria-label]="view().text" [title]="view().text" [style.color]="view().color"
      (click)="isExplaining.set(true)">
      <app-icon [name]="view().icon" />
    </button>
    @if (isExplaining()) {
      <app-dialog [heading]="view().text" (closed)="isExplaining.set(false)">
        @if (items.waitingCount(); as count) {
          <p>{{ texts.syncWaiting(count) }}</p>
        }
        <!-- Without a connection the Web App works as usual, so this is no error. -->
        @if (failure(); as failure) {
          <p [class.failure]="items.syncSummary() === 'problem'">{{ failureText(failure) }}</p>
        }
        <p>{{ texts.syncAutomatic }}</p>
        <button dialogAction matButton [disabled]="items.syncStatus().isRunning" disabledInteractive (click)="items.requestSync()">
          {{ items.syncStatus().isRunning ? texts.syncRunning : texts.syncNow }}
        </button>
        <button dialogAction matButton (click)="isExplaining.set(false)">{{ texts.close }}</button>
      </app-dialog>
    }
  `,
})
export class SyncStatusIcon {
  protected readonly texts = texts;
  protected readonly failureText = failureText;
  protected readonly items = inject(Items);
  protected readonly isExplaining = signal(false);
  protected readonly failure = computed(() => {
    const { result } = this.items.syncStatus();
    return result?.kind === 'failed' ? result.failure : undefined;
  });
  protected readonly view = computed(() => {
    const waiting = { icon: 'syncWaiting', color: 'var(--color-warning)' } as const;
    switch (this.items.syncSummary()) {
      case 'done':
        return { icon: 'syncDone', color: 'var(--color-ok)', text: texts.syncDone } as const;
      case 'waiting':
        return { ...waiting, text: this.items.syncStatus().isRunning ? texts.syncRunning : texts.itemWaiting };
      case 'offline':
        return { ...waiting, text: texts.syncOffline };
      case 'problem':
        return { icon: 'syncProblem', color: 'var(--color-error)', text: texts.syncProblem } as const;
    }
  });
}
