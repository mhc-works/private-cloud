import { Directive, ElementRef, afterNextRender, inject, input } from '@angular/core';
import { Title } from '@angular/platform-browser';

/**
 * For the heading of every page: names the page in the tab, and moves the focus there, so that a screen reader reads it.
 * The title ends up in the history of the browser, so it is never content of the User.
 */
@Directive({ selector: 'h1[appPageTitle]', host: { tabindex: '-1' } })
export class PageTitle {
  readonly appPageTitle = input.required<string>();

  constructor() {
    const title = inject(Title);
    const heading = inject<ElementRef<HTMLElement>>(ElementRef).nativeElement;
    afterNextRender(() => {
      title.setTitle(this.appPageTitle());
      heading.focus();
    });
  }
}
