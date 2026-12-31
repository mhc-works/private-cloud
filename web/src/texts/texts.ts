import type { Failure } from '../logic/failure.ts';
import { de } from './de.ts';
import { en } from './en.ts';

const languageOf = (locale: string) => new Intl.Locale(locale).language;
const translations = [en, de];

/** The first language of the browser that has a translation, otherwise English. It also decides the format of dates. */
const locale =
  navigator.languages.find((wanted) => translations.some(({ language }) => language === languageOf(wanted))) ?? en.language;

export const texts = translations.find(({ language }) => language === languageOf(locale)) ?? en;

const timeFormat = new Intl.DateTimeFormat(locale, { dateStyle: 'medium', timeStyle: 'short' });

/** The order of the alphabet, for lists. */
export const compareTexts = new Intl.Collator(locale).compare;

/** Date and time as on the clock of this device. */
export function timeText(time: string): string {
  return timeFormat.format(new Date(time));
}

/** Without a text for a new kind of failure this does not compile. */
export function failureText(failure: Failure): string {
  switch (failure.kind) {
    case 'rejected':
      return texts.errorCodes[failure.code];
    case 'unknownErrorCode':
      return texts.unknownErrorCode(failure.status);
    case 'httpError':
      return texts.httpError(failure.status);
    case 'tooManyRequests':
    case 'unreachable':
    case 'timedOut':
    case 'unexpectedAnswer':
    case 'noPasskeyUsed':
    case 'noPasskeyCreated':
    case 'passkeysNotSupported':
    case 'passkeyProblem':
    case 'nameInvalid':
    case 'codeMissing':
    case 'homeNetworkOnly':
    case 'setupUnanswered':
    case 'recoveryUnanswered':
    case 'sessionEnded':
    case 'signOutNotConfirmed':
    case 'changeRejected':
    case 'storageFailed':
    case 'storageDeleted':
    case 'unsentInTab':
    case 'dataNotDeleted':
      return texts[failure.kind];
  }
}
