import type { Texts } from './en.ts';

export const de: Texts = {
  language: 'de',
  appName: 'MHC Private Cloud',
  tryAgain: 'Erneut versuchen',

  areas: 'Bereiche',
  today: 'Heute',
  checklists: 'Checklisten',
  checklistsNotHereYet: 'Deine Checklisten gibt es im Browser noch nicht. Nutze sie bis dahin in der App auf deinem Handy.',

  signIn: 'Anmelden',
  signInText: 'Melde dich mit dem Passkey an, den du auch in der App nutzt.',
  signInForeignComputer:
    'An einem fremden Computer wählst du im Dialog des Browsers dein Handy und scannst den QR-Code. Der Passkey bleibt auf dem Handy.',
  signInTabOnly: 'Du bleibst nur angemeldet, solange dieser Tab offen ist. Auch Neuladen meldet dich ab.',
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
    'Den Recovery Code gibt der Admin auf dem Pi aus. Mit ihm legst du hier einen neuen Passkey an. Alle bisherigen Passkeys und alle Sessions auf anderen Geräten enden dabei. Das geht nur im Heimnetz.',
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
    backup_not_ready: 'Das Backup ist dafür nicht bereit. Es braucht ein bestätigtes Passwort und ein Ziel, das funktioniert.',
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
  sessionEnded:
    'Deine Session gilt nicht mehr: auf einem anderen Gerät abgemeldet oder 24 Stunden nicht genutzt. Bitte erneut anmelden.',
  signOutNotConfirmed:
    'Dieser Browser hat dich vergessen, aber der Core hat die Abmeldung nicht bestätigt. Seine Session endet spätestens nach 24 Stunden ohne Nutzung. Sofort beenden kannst du sie in der Geräteliste auf einem anderen Gerät.',
};
