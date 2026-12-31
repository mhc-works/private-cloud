import { Component, computed, inject } from '@angular/core';
import { MatButton } from '@angular/material/button';

import { failureText, texts } from '../texts/texts.ts';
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
