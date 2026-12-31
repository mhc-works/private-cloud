import type { CompleteRegistrationRequest, DefaultApi, PasskeyRegistration, SessionToken } from '../api/generated/index.ts';
import { askCore, failed, type CoreAnswer } from './core-connection.ts';
import type { Failure } from './failure.ts';
import { askForPasskey, newSession } from './sign-in.ts';

/** Same limit as in the Core, which counts characters like the spread operator, not UTF-16 units like `length`. */
const MAXIMUM_NAME_LENGTH = 64;
const HTTP_NOT_FOUND = 404;

/** Creates the first User of a fresh Core with a Setup Code and returns the token of the Session. */
export async function setUp(name: string, code: string, isRemembered: boolean): Promise<CoreAnswer<string>> {
  const userName = name.trim();
  if (userName === '' || [...userName].length > MAXIMUM_NAME_LENGTH) return failed({ kind: 'nameInvalid' });
  return register(code, isRemembered, {
    begin: (api, code) => api.beginSetup({ beginSetupRequest: { name: userName, code } }),
    complete: (api, completeRegistrationRequest) => api.completeSetup({ completeRegistrationRequest }),
    unanswered: { kind: 'setupUnanswered' },
  });
}

/** Replaces a lost passkey with a Recovery Code. All previous passkeys and Sessions of the User end. */
export async function recover(code: string, isRemembered: boolean): Promise<CoreAnswer<string>> {
  return register(code, isRemembered, {
    begin: (api, code) => api.beginRecovery({ beginRecoveryRequest: { code } }),
    complete: (api, completeRegistrationRequest) => api.completeRecovery({ completeRegistrationRequest }),
    unanswered: { kind: 'recoveryUnanswered' },
  });
}

interface Registration {
  begin: (api: DefaultApi, code: string) => Promise<PasskeyRegistration>;
  complete: (api: DefaultApi, request: CompleteRegistrationRequest) => Promise<SessionToken>;
  /** The failure if the answer to `complete` got lost */
  unanswered: Failure;
}

async function register(
  typedCode: string,
  isRemembered: boolean,
  { begin, complete, unanswered }: Registration,
): Promise<CoreAnswer<string>> {
  const code = typedCode.trim();
  if (code === '') return failed({ kind: 'codeMissing' });
  const begun = await askCore((api) => begin(api, code));
  if (!begun.ok) return failed(explained(begun.failure));
  const passkey = await askForPasskey(() => {
    const publicKey = PublicKeyCredential.parseCreationOptionsFromJSON(JSON.parse(begun.value.options));
    return navigator.credentials.create({ publicKey });
  });
  if (!passkey.ok) return passkey.failure.kind === 'noPasskeyUsed' ? failed({ kind: 'noPasskeyCreated' }) : passkey;
  const session = await askCore((api) =>
    complete(api, { ceremony: begun.value.ceremony, answer: passkey.value, ...newSession(isRemembered) }),
  );
  if (session.ok) return { ok: true, value: session.value.token };
  const failure = explained(session.failure);
  return failed(['unreachable', 'timedOut', 'unexpectedAnswer', 'httpError'].includes(failure.kind) ? unanswered : failure);
}

/** Outside the home network nginx answers with a 404 of its own, without a code of the Core. */
function explained(failure: Failure): Failure {
  return failure.kind === 'httpError' && failure.status === HTTP_NOT_FOUND ? { kind: 'homeNetworkOnly' } : failure;
}
