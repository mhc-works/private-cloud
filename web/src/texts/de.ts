import type { Texts } from './en.ts';

export const de: Texts = {
  language: 'de',
  appName: 'MHC Private Cloud',
  tryAgain: 'Erneut versuchen',

  areas: 'Bereiche',
  today: 'Heute',
  checklists: 'Checklisten',

  close: 'Schließen',
  cancel: 'Abbrechen',
  save: 'Speichern',
  delete: 'Löschen',

  todayRecent: 'Zuletzt bearbeitet',
  todayEmpty: 'Hier ist noch nichts. Lege unter „Checklisten“ deine erste Checkliste an.',
  path: 'Pfad',

  syncNow: 'Jetzt abgleichen',
  syncRunning: 'Abgleich läuft …',
  syncDone: 'Alles ist abgeglichen',
  syncOffline: 'Keine Verbindung zum Core',
  syncProblem: 'Der Abgleich klappt nicht',
  syncAutomatic: 'Die Web App gleicht von selbst ab: nach jeder Änderung und sobald wieder eine Verbindung besteht.',
  syncWaiting: (count) => (count === 1 ? '1 Checkliste wartet auf den Abgleich.' : `${count} Checklisten warten auf den Abgleich.`),
  itemSynced: 'Abgeglichen',
  itemWaiting: 'Wartet auf den Abgleich',
  itemConflict: 'Auf zwei Geräten verschieden geändert',

  signOutQuestion: (count) =>
    count === 1
      ? '1 Checkliste hat Änderungen, die der Core noch nicht hat. Beim Abmelden werden sie endgültig gelöscht.'
      : `${count} Checklisten haben Änderungen, die der Core noch nicht hat. Beim Abmelden werden sie endgültig gelöscht.`,
  signOutAnyway: 'Löschen und abmelden',
  unsentInMemory:
    'Dieser Tab hat noch Änderungen, die der Core nicht hat. Melde dich an, um sie zu senden, und schließe den Tab nicht vorher.',
  unsentInDatabase: 'Dieser Browser hat noch Änderungen, die der Core nicht hat. Melde dich an, um sie zu senden.',

  otherUser: 'Wem gehören die Daten?',
  otherUserQuestion: (count) =>
    count === 1
      ? 'Vorher hat jemand anderes diesen Browser genutzt. 1 Checkliste dieser Person fehlt vielleicht im Core. Wenn du fortfährst, wird sie endgültig gelöscht. Wenn du dich abmeldest, bleibt sie für diese Person erhalten.'
      : `Vorher hat jemand anderes diesen Browser genutzt. ${count} Checklisten dieser Person fehlen vielleicht im Core. Wenn du fortfährst, werden sie endgültig gelöscht. Wenn du dich abmeldest, bleiben sie für diese Person erhalten.`,
  sameNameQuestion: (count) =>
    count === 1
      ? 'Dein Konto wurde neu eingerichtet. In diesem Browser ist noch 1 Checkliste von vorher, die dem Core vielleicht fehlt. In dein Konto übernehmen oder endgültig löschen?'
      : `Dein Konto wurde neu eingerichtet. In diesem Browser sind noch ${count} Checklisten von vorher, die dem Core vielleicht fehlen. In dein Konto übernehmen oder endgültig löschen?`,
  takeOver: 'Übernehmen',
  deleteAndContinue: 'Löschen und fortfahren',

  checklistsLoading: 'Lade Checklisten …',
  checklistsEmpty: 'Noch keine Checklisten.',
  checklist: 'Checkliste',
  checklistNew: 'Neue Checkliste',
  checklistTitle: 'Titel',
  checklistProgress: (checked, all) => `${checked} von ${all} abgehakt`,
  checklistUnreadable: 'Diese Checkliste braucht eine neuere Version der Web App.',
  checklistMissing: 'Diese Checkliste gibt es nicht mehr.',
  checklistNoEntries: 'Noch keine Einträge.',
  checklistChecked: 'Abgehakt',
  checklistMore: 'Mehr',
  checklistRename: 'Umbenennen',
  checklistReorder: 'Reihenfolge ändern',
  checklistReorderDone: 'Reihenfolge fertig',
  checklistReset: 'Häkchen zurücksetzen',
  checklistResetQuestion: 'Alle Häkchen dieser Checkliste entfernen?',
  checklistResetConfirm: 'Zurücksetzen',
  checklistResetDone: 'Alle Häkchen sind entfernt.',
  checklistDelete: 'Checkliste löschen',
  checklistDeleteQuestion: (title) => `„${title}“ auf allen deinen Geräten löschen?`,
  checklistDeleteUnreadableQuestion: 'Diese Checkliste auf allen deinen Geräten löschen?',
  checklistDeleteVersions: 'Alle noch offenen Fassungen werden mit gelöscht.',
  conflictWhichTitle: 'Welcher Titel gilt?',
  conflictWhichText: 'Welcher Text gilt?',
  conflictWhichVersion: 'Welche Fassung gilt?',
  conflictKeepOrDelete: 'Behalten oder löschen?',
  conflictEntryDeleted: (text) => `Ein Gerät hat „${text}“ gelöscht, ein anderes hat den Eintrag geändert.`,
  conflictChecklistDeleted: 'Ein Gerät hat diese Checkliste gelöscht, ein anderes hat sie geändert.',
  conflictUnreadable: 'Zum Entscheiden brauchst du eine neuere Version der Web App. Bis dahin bleiben alle Fassungen erhalten.',
  conflictChecked: (text) => `${text} (abgehakt)`,
  conflictKeep: 'Behalten',
  conflictKeepAll: 'Alle als Einträge behalten',
  conflictApply: 'Übernehmen',
  conflictLater: 'Später',
  entryConflict: (text) => `${text}: auf zwei Geräten verschieden geändert, entscheiden`,
  entryNew: 'Neuer Eintrag',
  entryAdd: 'Hinzufügen',
  entryAdded: (text) => `Hinzugefügt: ${text}`,
  entryEdit: 'Eintrag bearbeiten',
  entryText: 'Text',
  entryEditNamed: (text) => `${text} bearbeiten`,
  entryChecked: (text) => `Abgehakt: ${text}`,
  entryUnchecked: (text) => `Nicht abgehakt: ${text}`,
  entryDeleted: (text) => `Gelöscht: ${text}`,
  entryMoveUp: (text) => `${text} nach oben`,
  entryMoveDown: (text) => `${text} nach unten`,
  entryMoved: (text, place, count) => `${text}: Platz ${place} von ${count}`,
  textChangedMeanwhile: (current) =>
    `Ein anderes Gerät hat das inzwischen in „${current}“ geändert. Speichere noch einmal, um es zu ersetzen.`,
  textTooLarge: 'Die Checkliste würde zu groß.',
  notStored:
    'Der Browser konnte diese Änderung nicht speichern. Vielleicht ist sein Speicher voll oder gesperrt, oder eine neuere Version der Web App ist in einem anderen Tab offen. Bitte erneut versuchen.',

  signIn: 'Anmelden',
  signInText: 'Melde dich mit dem Passkey an, den du auch in der App nutzt.',
  signInForeignComputer:
    'An einem fremden Computer wählst du im Dialog des Browsers dein Handy und scannst den QR-Code. Der Passkey bleibt auf dem Handy.',
  rememberMe: 'An mich erinnern',
  rememberMeText:
    'Dieser Browser speichert dann deine Session und alle deine Checklisten, bis du dich abmeldest, damit sie auch ohne Netz da sind; der Browser kann sie von selbst löschen. Wähle das nur an deinem eigenen Computer: Ohne Häkchen meldet dich Schließen oder Neuladen dieses Tabs ab.',
  signInStart: 'Mit Passkey anmelden',
  signInRunning: 'Anmeldung läuft …',

  coreChecking: 'Prüfe den Core …',
  coreNotReady: 'Der Core ist nicht bereit',

  setup: 'Setup',
  setupText:
    'Dieser Core hat noch keinen User. Der erste User wird Admin und meldet sich mit einem Passkey an; ein Kennwort gibt es nicht. Das Setup geht nur im Heimnetz.',
  setupName: 'Username',
  setupNameHelp: 'Du brauchst ihn nur, um einen verlorenen Passkey zu ersetzen.',
  setupCode: 'Setup Code',
  setupStart: 'Passkey anlegen',
  setupRunning: 'Setup läuft …',

  recoveryOpen: 'Passkey verloren?',
  recovery: 'Passkey ersetzen',
  recoveryText:
    'Den Recovery Code gibt der Admin auf dem Pi aus. Mit ihm legst du hier einen neuen Passkey an. Alle bisherigen Passkeys und alle Sessions auf anderen Geräten gelten danach nicht mehr. Das geht nur im Heimnetz.',
  recoveryCode: 'Recovery Code',
  recoveryCodeName: 'Name',
  recoveryStart: 'Neuen Passkey anlegen',
  recoveryRunning: 'Passkey wird ersetzt …',

  codeCommand: 'Auf dem Pi:',
  passkeyStorage:
    'Speichere den Passkey in deinem Passwortmanager oder auf deinem Handy. Liegt er nur auf diesem Computer, funktioniert er nicht in der App und geht mit dem Computer verloren.',

  account: 'Konto',
  accountLoading: 'Lade Geräte …',
  devices: 'Deine Geräte',
  deviceWithoutName: 'Gerät ohne Namen',
  currentDevice: (name) => `${name} · Dieses Gerät`,
  lastUsed: (time) => `Zuletzt genutzt: ${time}`,
  signOutDevice: 'Abmelden',
  signOutNamedDevice: (name) => `Abmelden: ${name}`,
  signOut: 'Auf diesem Gerät abmelden',

  errorCodes: {
    invalid_input: 'Der Core hat die Eingabe abgelehnt. Bitte prüfen und erneut versuchen.',
    unknown_ceremony: 'Das hat zu lange gedauert. Bitte erneut versuchen.',
    passkey_rejected: 'Der Core hat den Passkey nicht angenommen.',
    not_signed_in: 'Du bist nicht angemeldet. Bitte mit dem Passkey anmelden.',
    sign_in_rejected: 'Der Core hat den Passkey nicht angenommen. Gehört er zu einem User dieses Core?',
    invalid_code: 'Der Code stimmt nicht, ist abgelaufen oder schon verbraucht. Auf dem Pi einen neuen ausgeben und erneut versuchen.',
    admin_only: 'Das kann nur der Admin.',
    confirmation_rejected: 'Die Bestätigung mit dem Passkey hat nicht geklappt. Nichts wurde geändert. Bitte erneut versuchen.',
    unknown_session: 'Dieses Gerät ist schon abgemeldet.',
    unknown_operation: 'Der Core kennt diese Anfrage nicht. Bitte die Seite neu laden.',
    setup_completed: 'Dieser Core ist schon eingerichtet. Das Setup gibt es nur einmal.',
    backup_not_ready:
      'Das Backup ist dafür nicht bereit. Vielleicht hat ein anderes Gerät etwas geändert: Es braucht ein bestätigtes Passwort und ein Ziel, das funktioniert.',
    internal: 'Der Core hat einen internen Fehler. Bitte später erneut versuchen.',
    unavailable: 'Der Core ist nicht bereit: Seine Datenbank antwortet nicht.',
  },
  unknownErrorCode: (status) =>
    `Der Core meldet einen Fehler, den diese Seite nicht kennt (HTTP ${status}). Bitte die Seite neu laden oder es später erneut versuchen.`,
  httpError: (status) => `Der Core antwortet nicht wie erwartet (HTTP ${status}). Bitte später erneut versuchen.`,
  tooManyRequests: 'Zu viele Anfragen. Bitte kurz warten und erneut versuchen.',
  unreachable: 'Der Core ist nicht erreichbar. Bitte die Verbindung prüfen.',
  timedOut: 'Der Core antwortet nicht rechtzeitig. Bitte die Verbindung prüfen.',
  unexpectedAnswer: 'Statt des Core kam eine unerwartete Antwort. Bitte später erneut versuchen.',
  noPasskeyUsed:
    'Es wurde kein Passkey genutzt: Der Dialog wurde geschlossen, es hat zu lange gedauert, oder hier gibt es keinen Passkey für diesen Core.',
  noPasskeyCreated:
    'Es wurde kein Passkey angelegt: Der Dialog wurde geschlossen, es hat zu lange gedauert, oder das Gerät hat keine Bildschirmsperre. Bitte erneut versuchen.',
  passkeysNotSupported: 'Dieser Browser ist zu alt für die Anmeldung. Bitte aktualisiere ihn.',
  passkeyProblem: 'Der Browser konnte keinen Passkey nutzen. Bitte erneut versuchen.',
  nameInvalid: 'Bitte einen Namen mit höchstens 64 Zeichen eingeben.',
  codeMissing: 'Bitte den Code vom Pi eingeben.',
  homeNetworkOnly:
    'Das geht nur im Heimnetz, damit niemand von außen Zugang bekommt. Bitte dieses Gerät mit dem WLAN zu Hause verbinden und erneut versuchen. Ist es schon verbunden, führt die Domain es nicht direkt zum Pi: „Sicheres DNS“ im Browser und ein VPN ausschalten. Hilft das nicht, findet der Admin die Einstellungen für das DNS zu Hause in deploy/README.md unter „Setup“.',
  setupUnanswered:
    'Die Antwort des Core ging verloren. Das Setup kann trotzdem abgeschlossen sein: Dann zeigt diese Seite die Anmeldung, und du meldest dich mit dem eben angelegten Passkey an. Sonst bitte erneut versuchen.',
  recoveryUnanswered:
    'Die Antwort des Core ging verloren. Der neue Passkey kann trotzdem schon gelten: Bitte mit ihm anmelden. Geht das nicht, auf dem Pi einen neuen Recovery Code ausgeben.',
  changeRejected:
    'Der Core hat eine Änderung nicht angenommen. Sie bleibt in diesem Browser, und die Web App sendet sie beim nächsten Abgleich erneut.',
  sessionEnded:
    'Deine Session gilt nicht mehr: auf einem anderen Gerät abgemeldet oder zu lange nicht genutzt. Bitte erneut anmelden.',
  signOutNotConfirmed:
    'Dieser Browser hat dich vergessen, aber der Core hat die Abmeldung nicht bestätigt. Seine Session endet von selbst nach 24 Stunden ohne Nutzung, mit „An mich erinnern“ nach 90 Tagen. Sofort beenden kannst du sie in der Geräteliste auf einem anderen Gerät.',
  storageFailed:
    'Der Browser konnte seinen Speicher nicht nutzen. Vielleicht ist er voll oder gesperrt, oder eine neuere Version der Web App ist in einem anderen Tab offen: Dann die Seite neu laden. Ohne „An mich erinnern“ geht die Anmeldung auch ohne den Speicher.',
  storageDeleted:
    'Die Daten der Web App sind nicht mehr im Speicher dieses Browsers: Du hast dich in einem anderen Tab abgemeldet, oder der Browser hat sie gelöscht. Bitte erneut anmelden.',
  unsentInTab:
    'Dieser Tab hat Änderungen, die der Core noch nicht hat, und der Speicher dieses Browsers auch. Bitte zuerst ohne „An mich erinnern“ anmelden, damit die aus diesem Tab hinausgehen.',
  dataNotDeleted:
    'Du bist abgemeldet, aber dieser Browser konnte deine Daten nicht löschen. Bitte lösche die Daten dieser Website in den Einstellungen des Browsers.',
};
