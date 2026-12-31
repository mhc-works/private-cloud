//! Passkeys of the Android App and the Web App. webauthn-rs-core checks them; this module only sets the policy.
//!
//! The wrapper crate webauthn-rs does not fit: its registration that asks for a discoverable credential is limited to the
//! Google Password Manager.

use std::fmt;
use std::str::FromStr;

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use url::Url;
use webauthn_rs_core::WebauthnCore;
use webauthn_rs_core::error::WebauthnError;
use webauthn_rs_core::proto::{
    AuthenticationResult, AuthenticationState, Credential, PublicKeyCredential,
    PublicKeyCredentialCreationOptions, PublicKeyCredentialRequestOptions, RegistrationState,
    UserVerificationPolicy,
};

use crate::ceremony;
use crate::database::UserId;

const RELYING_PARTY_NAME: &str = "Private Cloud";

#[derive(Debug, thiserror::Error)]
#[error("invalid value")]
pub struct InvalidValue;

/// The domain to which the passkeys are bound.
pub struct RelyingPartyId(String);

impl FromStr for RelyingPartyId {
    type Err = InvalidValue;

    fn from_str(text: &str) -> Result<Self, InvalidValue> {
        // A URL parser changes or splits off everything that is not a plain, lower-case domain.
        let url = Url::parse(&format!("https://{text}")).map_err(|_| InvalidValue)?;
        if url.domain() != Some(text) {
            return Err(InvalidValue);
        }
        Ok(Self(text.to_owned()))
    }
}

/// SHA-256 of a certificate that signs the Android App. It is public.
pub struct CertificateFingerprint([u8; 32]);

impl CertificateFingerprint {
    /// The origin that Android names for an app with this certificate.
    fn origin(&self) -> Result<Url, InvalidValue> {
        let hash = URL_SAFE_NO_PAD.encode(self.0);
        Url::parse(&format!("android:apk-key-hash:{hash}")).map_err(|_| InvalidValue)
    }
}

/// Hexadecimal, with or without colons, as `keytool` prints it.
impl FromStr for CertificateFingerprint {
    type Err = InvalidValue;

    fn from_str(text: &str) -> Result<Self, InvalidValue> {
        let digits = text
            .chars()
            .filter(|character| *character != ':')
            .map(|character| {
                character
                    .to_digit(16)
                    .and_then(|digit| digit.try_into().ok())
            })
            .collect::<Option<Vec<u8>>>()
            .ok_or(InvalidValue)?;
        let (pairs, []) = digits.as_chunks::<2>() else {
            return Err(InvalidValue);
        };
        let bytes: Vec<u8> = pairs.iter().map(|[high, low]| high << 4 | low).collect();
        Ok(Self(bytes.try_into().map_err(|_| InvalidValue)?))
    }
}

/// `AA:BB:...`, the form that asset links require.
impl fmt::Display for CertificateFingerprint {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (index, byte) in self.0.iter().enumerate() {
            if index > 0 {
                formatter.write_str(":")?;
            }
            write!(formatter, "{byte:02X}")?;
        }
        Ok(())
    }
}

pub struct Passkeys {
    webauthn: WebauthnCore,
    certificates: Vec<CertificateFingerprint>,
}

impl Passkeys {
    /// Accepts passkeys only from the Web App under exactly this domain and from Android apps with one of these
    /// certificates.
    pub fn new(
        relying_party_id: &RelyingPartyId,
        certificates: Vec<CertificateFingerprint>,
    ) -> Result<Self, InvalidValue> {
        let web_origin =
            Url::parse(&format!("https://{}", relying_party_id.0)).map_err(|_| InvalidValue);
        let allowed_origins = certificates
            .iter()
            .map(CertificateFingerprint::origin)
            .chain([web_origin])
            .collect::<Result<_, _>>()?;
        let webauthn = WebauthnCore::new_unsafe_experts_only(
            RELYING_PARTY_NAME,
            &relying_party_id.0,
            allowed_origins,
            ceremony::VALIDITY,
            None, // no subdomains
            None, // no other ports
        );
        Ok(Self {
            webauthn,
            certificates,
        })
    }

    pub fn certificates(&self) -> &[CertificateFingerprint] {
        &self.certificates
    }

    /// The passkey names its User by the ID, so a sign-in needs no user name.
    pub fn begin_registration(
        &self,
        user_id: UserId,
        user_name: &str,
    ) -> Result<(PublicKeyCredentialCreationOptions, RegistrationState), WebauthnError> {
        let registration = self
            .webauthn
            .new_challenge_register_builder(user_id.0.as_bytes(), user_name, user_name)?
            .user_verification_policy(UserVerificationPolicy::Required)
            .require_resident_key(true);
        let (response, state) = self.webauthn.generate_challenge_register(registration)?;
        Ok((response.public_key, state))
    }

    /// `answer` is the `RegistrationResponseJSON` of the device.
    pub fn complete_registration(
        &self,
        answer: &str,
        state: &RegistrationState,
    ) -> Result<Credential, WebauthnError> {
        let answer = serde_json::from_str(answer).map_err(WebauthnError::ParseJSONFailure)?;
        self.webauthn.register_credential(&answer, state, None)
    }

    /// Names no passkeys, so the device offers those it holds for the relying party.
    pub fn begin_authentication(
        &self,
    ) -> Result<(PublicKeyCredentialRequestOptions, AuthenticationState), WebauthnError> {
        let authentication = self.webauthn.new_challenge_authenticate_builder(
            Vec::new(),
            Some(UserVerificationPolicy::Required),
        )?;
        let (response, state) = self
            .webauthn
            .generate_challenge_authenticate(authentication)?;
        Ok((response.public_key, state))
    }

    /// `credential` is the stored passkey that the answer names. A counter that does not grow is an error.
    pub fn complete_authentication(
        &self,
        answer: &PublicKeyCredential,
        state: &AuthenticationState,
        credential: &Credential,
    ) -> Result<AuthenticationResult, WebauthnError> {
        self.webauthn
            .authenticate_single_credential(answer, state, credential)
    }
}
