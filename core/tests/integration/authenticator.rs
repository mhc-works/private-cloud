//! Software authenticator: answers passkey options as the Credential Manager of an Android phone does.
//! webauthn-authenticator-rs does not fit: its `SoftPasskey` refuses discoverable credentials, and its client accepts
//! only web origins.

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use p256::ecdsa::signature::Signer;
use p256::ecdsa::{Signature, SigningKey};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::http::ANDROID_ORIGIN;

const FLAG_USER_PRESENT: u8 = 0x01;
const FLAG_USER_VERIFIED: u8 = 0x04;
/// Android synchronizes passkeys: backup eligible and backed up.
const FLAGS_SYNCHRONIZED: u8 = 0x08 | 0x10;
const FLAG_ATTESTED_CREDENTIAL: u8 = 0x40;
const AAGUID: [u8; 16] = [0; 16];

/// Holds one passkey. Change the public fields for a faulty answer.
pub struct SoftwareAuthenticator {
    pub origin: String,
    pub verifies_user: bool,
    /// Stays 0 for synchronized passkeys; others count every use.
    pub sign_count: u32,
    pub credential_id: [u8; 32],
    pub user_handle: Value,
    key: SigningKey,
}

impl SoftwareAuthenticator {
    pub fn new() -> Self {
        Self {
            origin: ANDROID_ORIGIN.into(),
            verifies_user: true,
            sign_count: 0,
            key: SigningKey::from_slice(&rand::random::<[u8; 32]>()).unwrap(),
            credential_id: rand::random(),
            user_handle: Value::Null,
        }
    }

    /// From `PublicKeyCredentialCreationOptions` to `RegistrationResponseJSON`, without attestation.
    pub fn register(&mut self, options: &str) -> String {
        let options: Value = serde_json::from_str(options).unwrap();
        self.user_handle = options["user"]["id"].clone();

        let mut authenticator_data = self.authenticator_data(
            options["rp"]["id"].as_str().unwrap(),
            FLAG_ATTESTED_CREDENTIAL,
        );
        authenticator_data.extend(AAGUID);
        authenticator_data.extend(
            u16::try_from(self.credential_id.len())
                .unwrap()
                .to_be_bytes(),
        );
        authenticator_data.extend(self.credential_id);
        authenticator_data.extend(self.cose_public_key());

        // CBOR: {"fmt": "none", "attStmt": {}, "authData": <bytes with a one-byte length>}
        let mut attestation_object = b"\xa3\x63fmt\x64none\x67attStmt\xa0\x68authData\x58".to_vec();
        attestation_object.push(authenticator_data.len().try_into().unwrap());
        attestation_object.extend(authenticator_data);

        self.answer(json!({
            "clientDataJSON": URL_SAFE_NO_PAD.encode(self.client_data("webauthn.create", &options)),
            "attestationObject": URL_SAFE_NO_PAD.encode(attestation_object),
            "transports": ["internal", "hybrid"],
        }))
    }

    /// From `PublicKeyCredentialRequestOptions` to `AuthenticationResponseJSON`.
    pub fn sign_in(&self, options: &str) -> String {
        let options: Value = serde_json::from_str(options).unwrap();
        let client_data = self.client_data("webauthn.get", &options);
        let authenticator_data = self.authenticator_data(options["rpId"].as_str().unwrap(), 0);
        let signed = [
            authenticator_data.as_slice(),
            Sha256::digest(&client_data).as_slice(),
        ]
        .concat();
        let signature: Signature = self.key.sign(&signed);

        self.answer(json!({
            "clientDataJSON": URL_SAFE_NO_PAD.encode(client_data),
            "authenticatorData": URL_SAFE_NO_PAD.encode(authenticator_data),
            "signature": URL_SAFE_NO_PAD.encode(signature.to_der()),
            "userHandle": self.user_handle,
        }))
    }

    fn answer(&self, response: Value) -> String {
        let id = URL_SAFE_NO_PAD.encode(self.credential_id);
        json!({
            "id": id,
            "rawId": id,
            "type": "public-key",
            "authenticatorAttachment": "platform",
            "clientExtensionResults": {},
            "response": response,
        })
        .to_string()
    }

    fn client_data(&self, ceremony_type: &str, options: &Value) -> Vec<u8> {
        json!({
            "type": ceremony_type,
            "challenge": options["challenge"],
            "origin": self.origin,
            "androidPackageName": "com.mhc_works.privatecloud",
        })
        .to_string()
        .into_bytes()
    }

    fn authenticator_data(&self, relying_party_id: &str, additional_flags: u8) -> Vec<u8> {
        let mut flags = FLAG_USER_PRESENT | FLAGS_SYNCHRONIZED | additional_flags;
        if self.verifies_user {
            flags |= FLAG_USER_VERIFIED;
        }
        let mut data = Sha256::digest(relying_party_id).to_vec();
        data.push(flags);
        data.extend(self.sign_count.to_be_bytes());
        data
    }

    /// CBOR: {1: 2 (EC2), 3: -7 (ES256), -1: 1 (P-256), -2: x, -3: y}
    fn cose_public_key(&self) -> Vec<u8> {
        let point = self.key.verifying_key().to_sec1_point(false);
        let mut key = b"\xa5\x01\x02\x03\x26\x20\x01\x21\x58\x20".to_vec();
        key.extend(point.x().unwrap());
        key.extend(b"\x22\x58\x20");
        key.extend(point.y().unwrap());
        key
    }
}
