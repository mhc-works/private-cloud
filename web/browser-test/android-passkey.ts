import { createHash, generateKeyPairSync, randomBytes } from 'node:crypto';

const USER_PRESENT = 0x01;
const USER_VERIFIED = 0x04;
/** Android synchronizes passkeys: backup eligible and backed up. */
const SYNCHRONIZED = 0x08 | 0x10;
const ATTESTED_CREDENTIAL = 0x40;

/** A passkey as the Android App creates it at the Setup, and as a password manager brings it into the browser. */
export function createAndroidPasskey(optionsText: string) {
  const options = JSON.parse(optionsText);
  const { privateKey, publicKey } = generateKeyPairSync('ec', { namedCurve: 'P-256' });
  const { x = '', y = '' } = publicKey.export({ format: 'jwk' });
  const credentialId = randomBytes(32);

  const authenticatorData = Buffer.concat([
    createHash('sha256').update(options.rp.id).digest(),
    Buffer.from([USER_PRESENT | USER_VERIFIED | SYNCHRONIZED | ATTESTED_CREDENTIAL]),
    Buffer.alloc(4), // sign count
    Buffer.alloc(16), // AAGUID
    Buffer.from([0, credentialId.length]),
    credentialId,
    // CBOR: {1: 2 (EC2), 3: -7 (ES256), -1: 1 (P-256), -2: x, -3: y}
    Buffer.from('a5010203262001215820', 'hex'),
    Buffer.from(x, 'base64url'),
    Buffer.from('225820', 'hex'),
    Buffer.from(y, 'base64url'),
  ]);
  // CBOR: {"fmt": "none", "attStmt": {}, "authData": <bytes with a one-byte length>}
  const attestationObject = Buffer.concat([
    Buffer.from('\xa3\x63fmt\x64none\x67attStmt\xa0\x68authData\x58', 'latin1'),
    Buffer.from([authenticatorData.length]),
    authenticatorData,
  ]);
  const fingerprint = Buffer.from(process.env.ANDROID_FINGERPRINT!.replaceAll(':', ''), 'hex');
  const clientData = JSON.stringify({
    type: 'webauthn.create',
    challenge: options.challenge,
    origin: `android:apk-key-hash:${fingerprint.toString('base64url')}`,
    androidPackageName: 'com.mhc_works.privatecloud',
  });
  const id = credentialId.toString('base64url');
  return {
    /** `RegistrationResponseJSON` */
    answer: JSON.stringify({
      id,
      rawId: id,
      type: 'public-key',
      authenticatorAttachment: 'platform',
      clientExtensionResults: {},
      response: {
        clientDataJSON: Buffer.from(clientData).toString('base64url'),
        attestationObject: attestationObject.toString('base64url'),
        transports: ['internal', 'hybrid'],
      },
    }),
    /** For `WebAuthn.addCredential` of the Chrome DevTools Protocol */
    credential: {
      credentialId: credentialId.toString('base64'),
      isResidentCredential: true,
      rpId: options.rp.id,
      privateKey: privateKey.export({ format: 'der', type: 'pkcs8' }).toString('base64'),
      userHandle: Buffer.from(options.user.id, 'base64url').toString('base64'),
      backupEligibility: true,
      backupState: true,
    },
  };
}
