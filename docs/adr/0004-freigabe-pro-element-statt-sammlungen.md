# Share pro Item statt Sammlungen

Jedes Item hat einen eigenen Schlüssel und wird einzeln mit anderen Usern geteilt, mit den Rechten „lesen“ oder „bearbeiten“. Zusätzlich kann der User alle Items mit einem Tag freigeben, wahlweise auch alle künftig so getaggten. Einen Behälter wie Sammlung, Space oder Ordner, in dem ein Item liegen muss, gibt es nicht. Shares gehen immer vom Besitzer aus: Wer nur bearbeiten darf, kann ein Item weder weiter teilen noch löschen, und ein von ihm gesetzter Tag gibt nichts frei.

## Considered Options

- **Sammlungen** (jedes Item liegt in genau einer, geteilt wird die Sammlung) wurden verworfen. Sie sparen Schlüssel-Umhüllungen und machen einen Entzug billiger, weil nur ein Schlüssel gewechselt wird. Dafür zwingen sie den User, einen zusätzlichen Container zu pflegen. Den einzigen Vorteil, den man in der Bedienung merkt (neue Items sind automatisch geteilt), liefert auch der dynamische Share über einen Tag.

## Consequences

- Beim Teilen und beim Entzug entsteht Arbeit pro Item: Umhüllen bzw. Schlüsselwechsel und Neuverschlüsselung. Bei Haushaltsgrößen ist das auf dem Pi tragbar.
- Items der Data Class Vault dürfen geteilt werden, aber nur mit Usern desselben Core. Bei Shares über einen Tag fragt die App ausdrücklich nach.

## Nachtrag (ADR 0013)

- Ein Share hat die Stufen Lesen, Bearbeiten und Verwalten. Verwalten darf weiter teilen, bis zur eigenen Stufe; das weicht die Regel auf, dass nur der Besitzer teilt.
- Ein Item hat einen oder mehrere gleichberechtigte **Owner** statt eines Besitzers.
- Im Module Drive gibt es **Folder** als Behälter, mit Vererbung der Rechte. Andere Modules bleiben ohne Behälter.

## Nachtrag (ADR 0014)

- Items haben keinen eigenen Schlüssel mehr. Umhüllen, Schlüsselwechsel und Neuverschlüsselung beim Teilen und beim Entzug entfallen; ein Share ist ein Recht in der Datenbank.
- Encrypted Items lassen sich zunächst nicht teilen.
