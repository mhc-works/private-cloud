# Model-Labels

Jedes Ticket mit `ready-for-agent` trägt genau ein Model-Label. Es sagt, mit welchem Model das Ticket umgesetzt werden soll. Wer eine Spec oder Tickets schreibt (`/to-spec`, `/to-tickets`), vergibt das Label beim Veröffentlichen. Wer ein Ticket aufgreift, arbeitet mit dem genannten Model oder einem stärkeren.

| Label          | Wann                                                                                                                                             |
| -------------- | ------------------------------------------------------------------------------------------------------------------------------------------------ |
| `model:fable`  | Sicherheitskritisch und über mehrere Schichten hinweg, oder mit einer offenen Annahme, die beim Bau geklärt werden muss.                           |
| `model:opus`   | Legt Muster fest, die spätere Tickets übernehmen, oder ist sicherheitsrelevant, folgt aber vorhandenen Mustern.                                    |
| `model:sonnet` | Gut beschriebene Standardarbeit, bei der Tests oder ein Smoke-Test Fehler abfangen.                                                               |
| `model:haiku`  | Rein mechanisch und ohne Entscheidung: Umbenennen nach fester Regel, Tippfehler, eine gepinnte Version anheben, Labels und Vermerke im Tracker.   |

## Regeln

- **Im Zweifel das stärkere Model.** Ein Fehler in Anmeldung, Session, Row-Level-Security oder Approved Outflows kostet mehr als der Preisunterschied.
- **Die Folgen eines Fehlers zählen, nicht die Größe.** Ein kleines Ticket, dessen Fehler eine Hintertür wäre, ist mindestens `model:opus`.
- **`model:haiku` nur, wenn das Ticket keine Entscheidung offen lässt.** Sobald Code entworfen oder zwischen zwei Wegen gewählt wird, ist es mindestens `model:sonnet`.
- **Tickets mit `ready-for-human` tragen kein Model-Label.**
- **Eine Spec nennt das Model pro Ticket**, damit die Wahl mit der Spec geprüft wird und nicht erst beim Veröffentlichen entsteht.
- **Sicherheitsprüfung ist ein eigenes Label.** Ob `/security-review` laufen muss, sagt `security-review`, unabhängig vom Model (`docs/agents/security-review-label.md`).

Die Namen bezeichnen die Model-Klasse, nicht eine Version; gemeint ist jeweils die aktuelle.
