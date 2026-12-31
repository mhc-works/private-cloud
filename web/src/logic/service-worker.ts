const ADDRESS = 'ngsw-worker.js';
/** The CSP allows this policy once, and it knows only this one address. */
const policy = globalThis.trustedTypes?.createPolicy('service-worker', { createScriptURL: () => ADDRESS });

/** The service worker of Angular (ngsw-config.json) keeps the program files, so that the Web App starts without a network. */
export function keepProgramFiles(): void {
  // Without it everything else works, so a failure is no reason to disturb the User.
  navigator.serviceWorker?.register((policy?.createScriptURL('') ?? ADDRESS) as string).catch(() => undefined);
}

// TypeScript does not know Trusted Types yet.
declare global {
  var trustedTypes:
    | { createPolicy(name: string, rules: { createScriptURL(value: string): string }): { createScriptURL(value: string): object } }
    | undefined;
}
