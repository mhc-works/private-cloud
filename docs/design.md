# Design of the Superapp

How the Android App and the Web App look and behave. ADR 0006 decides the technology: Compose and Angular, both with Material 3 and the tokens in `vertrag/design-tokens.json`. Colors, accents and motion are a first proposal and change during development; the rest changes only on purpose.

## Start

- Both open with **Today**: due Tasks, the Shopping List, what to cook, and the Items edited last. Each line opens its Item.
- One search over everything is reachable from Today, in the Web App from every page.

## Navigation

- **Areas:** Each Module is one area. Its own destinations are tabs or filters inside the area; no Module replaces the navigation of the Superapp.
- **Configurable:** Each User orders the areas once, for all devices. Today is always first. A phone shows the first four and "More", wider screens show all.
- **Always visible:** The navigation stays on detail pages too. Only the keyboard and a full-screen view may cover it.
- **Change the area:** A tap opens the area where the User left it. A tap on the current area goes to its start.
- **Go up:** Every page below the start of an area shows its path, e.g. "Files › House › Insurance". Each level is a link.
- **Back** undoes exactly one step, also across areas. It never replaces the path.
- **Account:** User, devices, sign-out and settings are on the account page, never in the content of Today. A small account icon leads there: in the heading of Today in the Android App, in the header of every page in the Web App.
- **Links** to other Items open them directly, whatever area they are in.

## Screen sizes

Layout follows the width of the window, not the kind of device.

| Width | Navigation | Content |
| --- | --- | --- |
| up to 599 | bar at the bottom | one column |
| 600 to 1023 | narrow rail on the left, label below the icon | list and detail side by side if both fit |
| from 1024 | on the left, label beside the icon | list and detail side by side |

The numbers are dp in the Android App and CSS pixels in the Web App. The Web App has a flat header (56 px) with search and account, and its content is at most 1360 px wide.

## Deep links

- Every area and every Item has one fixed address in the Web App. It contains only the area and the ID, never a title or other content, because addresses end up in histories and logs.
- An address gives no access. Without a Session the User signs in first and then lands on the target; only targets inside the Superapp are allowed. An Item that does not exist and one that the User may not see give the same answer.
- Android opens web links directly in an App only for domains that the package names when it is built. The published App does not know the domain of a Core, so such links open the Web App, which offers "Open in the App".

## Appearance (first proposal)

- Calm and flat: spacing and headings separate content, not boxes and shadows.
- The primary color marks actions and the current place. Each area has one accent color for its icon and small highlights.
- Light and dark follow the device.

## Every screen

- Has a state for loading, empty, offline and failure. Offline names what still waits for the Sync.
- The start of each area shows the Sync as a small icon at the edge of the heading: green for synced, yellow for waiting or offline, red for a problem, each with its own sign. If the device loses its network, the icon changes at once. A tap explains it. The Sync itself runs without the User.
- Every Item of every Module shows its own state as a small icon, in lists and beside its heading: synced, waiting for the Sync, or to be decided on. It is never a text in the list. Both apps use their `ItemStateIcon` for all of them.
- Marks what the User has to decide (a Conflict) with one small yellow sign at its place, never with a text or a question that comes by itself. A tap shows the versions. Everything else stays usable.
- Works with a screen reader, with the largest font of the system, and in the Web App with the keyboard alone. Icons without text have a label.
- Touch targets are at least 48 dp. Text has at least the contrast of WCAG AA, and color is never the only sign.

## Critical settings

A page whose settings could do real harm in other hands, e.g. the Backup, asks once when the User opens it who is there: the Android App for biometrics or the screen lock (`LockedPage`), the Web App for the passkey. Before that it shows and loads nothing. After that no single change asks again. Leaving the page locks it, and so do more than 5 minutes in the background; input on it stays. All other pages never ask.

## Checked entries

Checked entries of a list, e.g. a Checklist, move below the open ones, under their own heading ("Checked"). Their text is struck through, and text and check box are muted. This is only the display: the stored order does not change, so an entry without its check mark returns to its place. While reordering, all entries are in the stored order.

## Words

The German interface uses German words, also for the terms of the glossary: "Aufgaben", not "Tasks"; "Fassung", not "Revision". Code, API and docs keep the English terms.
