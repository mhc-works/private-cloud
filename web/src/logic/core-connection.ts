import { Configuration, DefaultApi, ErrorCode, FetchError, ResponseError } from '../api/generated/index.ts';
import type { Failure } from './failure.ts';

/** The dialog of the browser for the passkey lies between two requests; each request is short. */
const REQUEST_TIMEOUT_MILLISECONDS = 15_000;
const HTTP_UNAUTHORIZED = 401;
const HTTP_TOO_MANY_REQUESTS = 429;

export type CoreAnswer<T> = { ok: true; value: T } | { ok: false; failure: Failure };

export function failed(failure: Failure): { ok: false; failure: Failure } {
  return { ok: false, failure };
}

/** Calls the Core that delivered this page. The only place that knows the exceptions of the generated client. */
export async function askCore<T>(call: (api: DefaultApi) => Promise<T>, token?: string): Promise<CoreAnswer<T>> {
  const api = new DefaultApi(new Configuration({ basePath: '', accessToken: token, fetchApi: fetchWithoutTrace }));
  try {
    return { ok: true, value: await call(api) };
  } catch (error) {
    if (error instanceof ResponseError) return failed(await rejection(error.response, token !== undefined));
    if (error instanceof FetchError) {
      return failed({ kind: error.cause.name === 'TimeoutError' ? 'timedOut' : 'unreachable' });
    }
    return failed({ kind: 'unexpectedAnswer' });
  }
}

/**
 * `no-store` keeps the answers, which hold data of the User, out of the cache of the browser, and `ngsw-bypass` keeps the
 * request away from the service worker, which would also turn a missing network into an answer.
 */
const fetchWithoutTrace: typeof fetch = (address, options) => {
  const headers = new Headers(options?.headers);
  headers.set('ngsw-bypass', '');
  return fetch(address, { ...options, headers, cache: 'no-store', signal: AbortSignal.timeout(REQUEST_TIMEOUT_MILLISECONDS) });
};

async function rejection(response: Response, isWithSession: boolean): Promise<Failure> {
  const { status } = response;
  if (status === HTTP_TOO_MANY_REQUESTS) return { kind: 'tooManyRequests' };
  if (status === HTTP_UNAUTHORIZED && isWithSession) return { kind: 'sessionEnded' };
  const body: unknown = await response.json().catch(() => undefined);
  const text = typeof body === 'object' && body !== null && 'error' in body ? body.error : undefined;
  if (typeof text !== 'string') return { kind: 'httpError', status };
  const code = Object.values(ErrorCode).find((known) => known === text);
  return code === undefined ? { kind: 'unknownErrorCode', status } : { kind: 'rejected', code };
}
