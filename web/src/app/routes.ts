import type { Routes, UrlMatcher } from '@angular/router';

import { Account } from './account.ts';
import { Checklists } from './checklists.ts';
import { Today } from './today.ts';

/** With and without the ID of a Checklist, so that the list stays as it is while the User opens one after the other. */
const checklists: UrlMatcher = (segments) => {
  const [area, id] = segments;
  if (area?.path !== 'checklists' || segments.length > 2) return null;
  return id === undefined ? { consumed: segments } : { consumed: segments, posParams: { id } };
};

// Every address holds only the area and the ID of an Item (docs/design.md).
export const routes: Routes = [
  { path: 'today', component: Today },
  { matcher: checklists, component: Checklists },
  { path: 'account', component: Account },
  { path: '**', redirectTo: 'today' },
];
