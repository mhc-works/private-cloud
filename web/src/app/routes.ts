import type { Routes } from '@angular/router';

import { Account } from './account.ts';
import { Checklists } from './checklists.ts';
import { Today } from './today.ts';

// Every address holds only the area and the ID of an Item (docs/design.md).
export const routes: Routes = [
  { path: 'today', component: Today },
  { path: 'checklists', component: Checklists },
  { path: 'account', component: Account },
  { path: '**', redirectTo: 'today' },
];
