## Web App

The Web App of the Superapp (Angular, ADR 0006). The Core delivers it under `/app/` from its own image and sets the security headers of the page (`core/src/web_app.rs`). Without a Session every address shows the sign-in with a passkey, and with it the recovery with a Recovery Code. A Core without a User shows the Setup instead. With a Session it shows the areas "Today" and "Checklists" and, behind the icon in the header, the account page with the User, the devices and the sign-out. Conflicts are marked; the Web App cannot decide them yet.

- `src/api/generated/`: the API client, generated from `../vertrag/openapi.yaml` by the OpenAPI Generator of the Android App (`../android/api/build.gradle.kts`). Never edit it. After a change to the contract run `scripts/gen.sh`.
- `src/logic/`: everything without Angular. `askCore` is the only place that knows the exceptions of the generated client; it turns them into a `Failure`. `registration.ts` does Setup and recovery, and knows that the 404 of nginx means "not in the home network".
  - `Sync` and `LocalItems` follow the same rules as those of the Android App. `LocalItems` works only through `ItemStore.transaction`: one step is all or nothing. Today `MemoryItemStore` is the only store.
  - `ChecklistContent` keeps every field that it does not know, also in entries and numbers. `Checklists` holds all actions of the User.
- `src/texts/`: all texts, and the choice of the language.
- `src/app/`: the user interface, one file per page. `Entry` asks the Core for its status and chooses between Setup and sign-in. `Session` holds the token; every request with the Session goes through `Session.request`.
  - `Items` connects the logic with the pages: Items as signals, when the Sync runs, warnings, and the texts that the User has not saved yet. No page asks the Core for Items itself.
  - `Dialog`, `Confirmation`, `TextDialog`, `SyncStatusIcon` and `ItemStateIcon` are for the pages of every area.
- `src/design-tokens.css`: generated from `../vertrag/design-tokens.json` with `node scripts/tokens.mjs`. `src/styles.scss` maps the tokens to Angular Material.

### Check

`scripts/check.sh` before every push; its last line is `OK` or `ERROR: ...`. CI and the pre-push hook run the same script. It needs Node 24 (at least 22.22) and JDK 17.

`scripts/browser-test.sh` tests the Web App in Chromium against the whole stack, with a passkey as the Android App creates it. It needs Linux, Docker and `npx playwright install chromium`. The workflow `core-image.yml` runs it; run it yourself after a change to the Web App or its delivery. `../android/scripts/two-devices-test.sh` runs the scenarios of `../vertrag/two-devices.json` with two Web Apps, two Android Apps and one of each against the real Core. Run it after a change to the Sync, the content or the contract; the workflow `two-devices.yml` runs it too.

There is no development server: passkeys need the domain and https, and only the Core sets the security headers.

### Rules

- **Session:** The token is only in memory. The Session ends when the User leaves or reloads the page, and the page is empty before the browser can keep it for "Back" (`Session.leavePage`).
- **Sign-out:** Only `Items.signOut`, so that the Items go with the Session. After a Session that the Core ended, changes that it lacks stay in memory, hidden, for the next sign-in of the same User.
- **No traces:** Never write anything of the User to a storage of the browser, a cookie, the history, the title of the page or the console. The browser test reads all of them. A code from the Pi is only in its field (`CodeField`): no signal, no name of the field, no autocomplete, and `pagehide` empties the form.
- **Browser test:** The tests of an area are in their own file, which `web-app.spec.ts` calls (`checklists.ts`), because one stack allows one Setup.
- **Order of the browser test:** `beforeAll` does the Setup in the browser, the only one, and then gives the phone the only passkey. A test that recovers must end with `replacePasskeyOnPhone`.
- **Addresses:** An address holds only the area and the ID of an Item. The sign-in appears at the address the User wanted; never pass an address on as a parameter.
- **Security headers:** Scripts, styles, icons and fonts come only from the Core. The CSP and Trusted Types refuse everything else, so never use `bypassSecurityTrust...` or `innerHTML`.
- **Texts:** No fixed texts in code. `src/logic/` returns a `Failure`; only `src/texts/` chooses the words. English (`en.ts`) and German (`de.ts`) always change together. A missing text, also for a new error code or failure, breaks the build.
- **Layout and accessibility:** `../docs/design.md`. Every page has one `<h1 [appPageTitle]>`: it names the tab and takes the focus. An icon without text needs a label on the element around it. The browser test checks width, touch targets and contrast: add new pages to it.
- **Tests:** Behaviour in the browser test, never against a mock of the Core. Logic without Angular also gets tests beside it (`*.test.ts`), which Node runs without a build: such a file imports from `src/api/generated` only types.
- **Dependencies:** Angular with its peers, and Playwright for the test. Another package needs a reason in the PR.
