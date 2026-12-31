import assert from 'node:assert/strict';
import { test } from 'node:test';

import { deviceName } from './device-name.ts';

const MOZILLA = 'Mozilla/5.0';
const WEBKIT = 'AppleWebKit/537.36 (KHTML, like Gecko)';

test('names browser and operating system', () => {
  for (const [userAgent, name] of [
    [`${MOZILLA} (Windows NT 10.0; Win64; x64) ${WEBKIT} Chrome/143.0 Safari/537.36`, 'Chrome (Windows)'],
    [`${MOZILLA} (Windows NT 10.0; Win64; x64) ${WEBKIT} Chrome/143.0 Safari/537.36 Edg/143.0`, 'Edge (Windows)'],
    [`${MOZILLA} (X11; Linux x86_64; rv:146.0) Gecko/20100101 Firefox/146.0`, 'Firefox (Linux)'],
    [`${MOZILLA} (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/26.1 Safari/605.1.15`, 'Safari (macOS)'],
    [`${MOZILLA} (iPhone; CPU iPhone OS 18_7 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) CriOS/143.0 Mobile/15E148 Safari/604.1`, 'Chrome (iOS)'],
    [`${MOZILLA} (Linux; Android 10; K) ${WEBKIT} Chrome/143.0 Mobile Safari/537.36`, 'Chrome (Android)'],
    ['something else', 'Browser'],
  ]) {
    assert.equal(deviceName(userAgent), name);
  }
});
