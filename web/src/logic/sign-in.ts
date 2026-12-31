import { askCore, failed, type CoreAnswer } from './core-connection.ts';
import { deviceName } from './device-name.ts';
import type { Failure } from './failure.ts';

/** Signs in with an existing passkey and returns the token of the new Session. */
export async function signIn(): Promise<CoreAnswer<string>> {
  const begun = await askCore((api) => api.beginSignIn());
  if (!begun.ok) return begun;
  const passkey = await askForPasskey(begun.value.options);
  if (!passkey.ok) return passkey;
  const session = await askCore((api) =>
    api.completeSignIn({
      completeSignInRequest: {
        ceremony: begun.value.ceremony,
        answer: passkey.value,
        device_name: deviceName(navigator.userAgent),
        is_persistent: false, // the token lives only in this tab
      },
    }),
  );
  return session.ok ? { ok: true, value: session.value.token } : session;
}

/** The browser checks that the options belong to the domain of this page. */
async function askForPasskey(options: string): Promise<CoreAnswer<string>> {
  if (!('PublicKeyCredential' in window && 'parseRequestOptionsFromJSON' in PublicKeyCredential)) {
    return failed({ kind: 'passkeysNotSupported' });
  }
  try {
    const publicKey = PublicKeyCredential.parseRequestOptionsFromJSON(JSON.parse(options));
    return { ok: true, value: JSON.stringify(await navigator.credentials.get({ publicKey })) };
  } catch (error) {
    return failed(passkeyFailure(error));
  }
}

function passkeyFailure(error: unknown): Failure {
  const isNotUsed = error instanceof DOMException && ['NotAllowedError', 'AbortError'].includes(error.name);
  return { kind: isNotUsed ? 'noPasskeyUsed' : 'passkeyProblem' };
}
