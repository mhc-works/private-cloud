import { bootstrapApplication } from '@angular/platform-browser';
import { provideRouter } from '@angular/router';

import { App } from './app/app.ts';
import { routes } from './app/routes.ts';
import { texts } from './texts/texts.ts';

document.documentElement.lang = texts.language;

void bootstrapApplication(App, { providers: [provideRouter(routes)] });
