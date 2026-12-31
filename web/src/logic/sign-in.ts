import { askCore, failed, type CoreAnswer } from './core-connection.ts';
import { deviceName } from './device-name.ts';
import type { Failure } from './failure.ts';

/** Signs in with an existing passkey and returns the token of the new Session. */
export async function signIn(isRemembered: boolean): Promise<CoreAnswer<string>> {
  const begun = await askCore((api) => api.beginSignIn());
  if (!begun.ok) return begun;
  const passkey = await askForPasskey(() => {
    const publicKey = PublicKeyCredential.parseRequestOptionsFromJSON(JSON.parse(begun.value.options));
    return navigator.credentials.get({ publicKey });
  });
  if (!passkey.ok) return passkey;
  const session = await askCore((api) =>
    api.completeSignIn({
      completeSignInRequest: { ceremony: begun.value.ceremony, answer: passkey.value, ...newSession(isRemembered) },
    }),
  );
  return session.ok ? { ok: true, value: session.value.token } : session;
}

/** Device name and kind of the new Session. */
export function newSession(isRemembered: boolean) {
  return { device_name: deviceName(navigator.userAgent), is_persistent: isRemembered };
}

/** The browser checks that the options in `ask` belong to the domain of this page. */
export async function askForPasskey(ask: () => Promise<Credential | null>): Promise<CoreAnswer<string>> {
  if (!('PublicKeyCredential' in window && 'parseRequestOptionsFromJSON' in PublicKeyCredential)) {
    return failed({ kind: 'passkeysNotSupported' });
  }
  try {
    return { ok: true, value: JSON.stringify(await ask()) };
  } catch (error) {
    return failed(passkeyFailure(error));
  }
}

function passkeyFailure(error: unknown): Failure {
  const isNotUsed = error instanceof DOMException && ['NotAllowedError', 'AbortError'].includes(error.name);
  return { kind: isNotUsed ? 'noPasskeyUsed' : 'passkeyProblem' };
}
