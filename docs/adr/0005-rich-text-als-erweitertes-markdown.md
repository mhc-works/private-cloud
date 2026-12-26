# Rich-Text als erweitertes Markdown

Notizen, Task-Beschreibungen, Recipes und Journal Entries nutzen denselben Rich Text. Gespeichert wird er als Markdown mit Erweiterungen für Textfarbe, Hervorhebung, Checkboxen und Links. Bearbeitet wird er in einem WYSIWYG-Editor (z. B. TipTap oder Milkdown), sodass der User das Markdown nie sieht.

## Considered Options

- **HTML** wurde verworfen: Zwei Fassungen desselben Inhalts unterscheiden sich in viel Markup-Rauschen, und das erschwert es dem Sync (ADR 0002), Änderungen an verschiedenen Textstellen zusammenzuführen.
- **Blockstruktur wie Notion/AFFiNE** wurde verworfen, weil sie einen eigenen Merge pro Block bräuchte.

## Consequences

- Die Erweiterungen für Farben sind eigene Syntax, die andere Markdown-Programme nicht verstehen. Für einen Export müssen sie umgewandelt oder entfernt werden.
