// The Web App as the other device of TwoDevicesTest (Android App): each line on standard input is a step, each line on
// standard output its answer.
import { createInterface } from 'node:readline';

import { createNodeDevice } from './node-device.ts';

const device = await createNodeDevice();
for await (const line of createInterface({ input: process.stdin })) {
  const answer = await device.perform(JSON.parse(line)).then(
    (value) => ({ value: value ?? null }),
    (error: Error) => ({ error: error.message }),
  );
  console.log(JSON.stringify(answer));
}
