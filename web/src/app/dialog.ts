import { Component, DestroyRef, ElementRef, afterNextRender, inject, input, output, viewChild } from '@angular/core';
import { MatButton } from '@angular/material/button';

import { texts } from '../texts/texts.ts';

let count = 0;

/** Covers the page from its first to its last moment in the template, and then gives the focus back. */
@Component({
  selector: 'app-dialog',
  template: `
    <dialog #dialog [attr.aria-labelledby]="headingId" (cancel)="cancelled($event)" (close)="closedByBrowser()">
      <h2 [id]="headingId">{{ heading() }}</h2>
      <ng-content />
      <div class="actions"><ng-content select="[dialogAction]" /></div>
    </dialog>
  `,
  styles: `
    dialog {
      background: var(--mat-sys-background);
      border: 1px solid var(--mat-sys-outline-variant);
      border-radius: 28px;
      box-sizing: border-box;
      color: inherit;
      max-width: 560px;
      padding: 24px;
      width: calc(100% - 32px);
    }
    dialog::backdrop { background: rgb(0 0 0 / 50%); }
    .actions { display: flex; flex-wrap: wrap; gap: 8px; justify-content: end; margin-block-start: 16px; }
    /* A long text scrolls behind the buttons, unless they would cover too much of it. */
    @media (height >= 480px) {
      dialog { padding-block-end: 0; scroll-padding-block-end: 96px; }
      .actions {
        background: var(--mat-sys-background);
        bottom: 0;
        margin-block-start: 0;
        padding-block: 16px 24px;
        position: sticky;
      }
    }
  `,
})
export class Dialog {
  readonly heading = input.required<string>();
  /** The User pressed Escape. The template then removes the dialog. */
  readonly closed = output();
  protected readonly headingId = `dialog-${count++}`;
  private readonly dialog = viewChild.required<ElementRef<HTMLDialogElement>>('dialog');
  private isDestroyed = false;

  constructor() {
    const opener = document.activeElement;
    afterNextRender(() => this.dialog().nativeElement.showModal());
    inject(DestroyRef).onDestroy(() => {
      this.isDestroyed = true;
      this.dialog().nativeElement.close();
      if (opener instanceof HTMLElement) opener.focus();
    });
  }

  /**
   * The browser would close the dialog at once, but tell so only later. If the User opens it again in between, that message
   * would close it.
   */
  protected cancelled(event: Event): void {
    event.preventDefault();
    this.closed.emit();
  }

  /** Only if the browser does not ask with `cancel` first. */
  protected closedByBrowser(): void {
    if (!this.isDestroyed) this.closed.emit();
  }
}

/** Asks before something is deleted. */
@Component({
  selector: 'app-confirmation',
  imports: [Dialog, MatButton],
  template: `
    <app-dialog [heading]="heading()" (closed)="closed.emit()">
      <p>{{ question() }}</p>
      <button dialogAction matButton (click)="closed.emit()">{{ texts.cancel }}</button>
      <button dialogAction matButton (click)="closed.emit(); confirmed.emit()">{{ confirmation() }}</button>
    </app-dialog>
  `,
})
export class Confirmation {
  readonly heading = input.required<string>();
  readonly question = input.required<string>();
  readonly confirmation = input.required<string>();
  readonly closed = output();
  readonly confirmed = output();
  protected readonly texts = texts;
}
