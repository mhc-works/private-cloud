import { Component, computed, input } from '@angular/core';

// The same icons as in android/app/src/main/res/drawable
const ICONS = {
  account:
    'M12,4a4,4 0,1 0,0 8a4,4 0,1 0,0 -8zM12,6a2,2 0,1 1,0 4a2,2 0,1 1,0 -4zM12,13c-2.67,0 -8,1.34 -8,4v3h16v-3c0,-2.66 -5.33,-4 -8,-4zM12,15c2.69,0 5.77,1.28 6,2v1H6v-0.99c0.2,-0.72 3.3,-2.01 6,-2.01z',
  checklists:
    'M3,6.5l1.4,-1.4 1.6,1.6 3.2,-3.2 1.4,1.4L6,9.5zM3,15.5l1.4,-1.4 1.6,1.6 3.2,-3.2 1.4,1.4L6,18.5zM13,6h8v2h-8zM13,15h8v2h-8z',
  today:
    'M5,4h2V2h2v2h6V2h2v2h2a2,2 0 0 1 2,2v13a2,2 0 0 1 -2,2H5a2,2 0 0 1 -2,-2V6a2,2 0 0 1 2,-2zM5,9v10h14V9zM7,11h5v5H7z',
};

export type IconName = keyof typeof ICONS;

/** Decoration for a screen reader: whoever uses an icon without text gives the element around it a label. */
@Component({
  selector: 'app-icon',
  template: `<svg viewBox="0 0 24 24" width="24" height="24" fill="currentColor" fill-rule="evenodd" aria-hidden="true">
    <path [attr.d]="path()" />
  </svg>`,
  styles: `:host { display: inline-flex; }`,
})
export class Icon {
  readonly name = input.required<IconName>();
  protected readonly path = computed(() => ICONS[this.name()]);
}
