# Library: Books als Common Data mit Owner, App Passwords für fremde Reader

Calibre wird als Module Library nachgebaut (ADR 0009). Datei und Metadaten eines **Book** sind **Common Data** mit einem **Owner**. Er sieht das Book zuerst allein und macht es über Shares einzelnen oder allen Usern sichtbar. Lesefortschritt, Bookmarks und Highlights sind Vault des Lesers. Fremde Reader wie Readest arbeiten über OPDS und KOSync ohne Sitzung. Dafür bekommen sie ein **App Password**, das nur den Schlüssel der Library öffnet, nie den User Key.

- **Owner verbirgt, schützt aber nicht:** Ein Book, das nur sein Owner sieht, ist vor anderen Usern verborgen, nicht vor dem Admin. Owner und Shares sind für den Server lesbar. Common Data ohne Owner verrät weiterhin nichts über User.
- **App Password pro Gerät und Module:** Es ist widerrufbar, und der Widerruf vernichtet den umhüllten Module-Schlüssel. Die Library ist das erste Module mit App Passwords; Kalender oder Drive können dasselbe Muster nutzen.

## Considered Options

- **Book als Vault pro User, gemeinsame Books über einen Share:** Verworfen, weil das zu aufwendig ist. Große Dateien lägen doppelt verschlüsselt vor, und OPDS könnte ohne Sitzung keine Datei ausliefern.
- **Book wahlweise als Vault oder als Common Data:** Verworfen, zwei Speicherorte für dasselbe Ding sind zu viel Komplexität.
- **Lesefortschritt lesbar beim Book statt im Vault:** Verworfen, das Leseverhalten ist persönlich.
- **Background Grant auf dem Server für KOSync:** Verworfen, er hielte die Library dauerhaft offen, statt nur während einer Anfrage.

## Consequences

- Der Admin kann jedes Book lesen und sieht, wem es gehört. Wer das für ein Buch nicht will, hat in der Library keinen Ort dafür.
- KOSync gleicht nur den Lesefortschritt ab. Bookmarks und Highlights aus Readest kommen nicht in die Library, bis es einen eigenen Reader oder einen Import gibt.
- Metadaten werden nicht in die Buchdateien geschrieben, damit Readest den Lesestand eines Buchs auf dem Gerät nicht verliert.

## Nachtrag (ADR 0014)

- Ein App Password ist ein Zugang für genau ein Gerät und ein Module, ohne Schlüssel. Der Widerruf sperrt den Zugang.
- Lesefortschritt, Bookmarks und Highlights bleiben Vault des Lesers und für den Server lesbar, solange der Leser sie nicht als Encrypted anlegt. Books selbst sind nie Encrypted.
