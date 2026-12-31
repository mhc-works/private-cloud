import { defineConfig } from '@playwright/test';

// scripts/browser-test.sh starts the stack and sets the environment variables.
const { CERTIFICATE_KEY_HASH, DOMAIN, PROXY_ADDRESS } = process.env;

export default defineConfig({
  testDir: 'browser-test',
  workers: 1,
  forbidOnly: true,
  reporter: 'list',
  use: {
    baseURL: `https://${DOMAIN}/app/`,
    locale: 'en-US',
    launchOptions: {
      args: [
        `--host-resolver-rules=MAP ${DOMAIN} ${PROXY_ADDRESS}`,
        // Trusts only the certificate of this run: Chromium refuses passkeys after a skipped certificate error.
        `--ignore-certificate-errors-spki-list=${CERTIFICATE_KEY_HASH}`,
      ],
    },
  },
});
