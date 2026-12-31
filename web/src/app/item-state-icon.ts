import { Component, computed, input } from '@angular/core';

import { texts } from '../texts/texts.ts';
import { Icon } from './icon.ts';

/** The state of one Item of any Module, in a list or beside its heading. Never as a text (docs/design.md). */
@Component({
  selector: 'app-item-state-icon',
  imports: [Icon],
  template: `<app-icon [name]="state().icon" />`,
  host: { role: 'img', '[attr.aria-label]': 'state().text', '[title]': 'state().text', '[style.color]': 'state().color' },
  styles: `:host { align-items: center; display: inline-flex; flex: none; justify-content: center; min-width: var(--touch-target); }`,
})
export class ItemStateIcon {
  readonly isWaiting = input(false);
  readonly hasConflict = input(false);
  protected readonly state = computed(() => {
    if (this.hasConflict()) return { icon: 'conflict', color: 'var(--color-warning)', text: texts.itemConflict } as const;
    if (this.isWaiting()) return { icon: 'syncWaiting', color: 'var(--color-warning)', text: texts.itemWaiting } as const;
    return { icon: 'syncDone', color: 'var(--color-ok)', text: texts.itemSynced } as const;
  });
}
