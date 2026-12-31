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
  passkeysNotSupported: 'Dieser Browser ist zu alt für die Anmeldung. Bitte aktualisiere ihn.',
  passkeyProblem: 'Der Browser konnte keinen Passkey nutzen. Bitte erneut versuchen.',
  sessionEnded:
    'Deine Session gilt nicht mehr: auf einem anderen Gerät abgemeldet oder 24 Stunden nicht genutzt. Bitte erneut anmelden.',
  signOutNotConfirmed:
    'Dieser Browser hat dich vergessen, aber der Core hat die Abmeldung nicht bestätigt. Seine Session endet spätestens nach 24 Stunden ohne Nutzung. Sofort beenden kannst du sie in der Geräteliste auf einem anderen Gerät.',
};
