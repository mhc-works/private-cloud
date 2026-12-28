use axum::Json;
use axum::extract::State;
use serde::Serialize;
use utoipa::ToSchema;

use super::AppState;

const ANDROID_PACKAGE_NAME: &str = "com.mhc_works.privatecloud";
/// Shares passkeys with the app. The relation for opening links of the domain is left out on purpose.
const PASSKEY_RELATION: &str = "delegate_permission/common.get_login_creds";

#[derive(Serialize, ToSchema)]
pub struct AssetLink {
    relation: [&'static str; 1],
    target: AssetLinkTarget,
}

#[derive(Serialize, ToSchema)]
struct AssetLinkTarget {
    namespace: &'static str,
    package_name: &'static str,
    sha256_cert_fingerprints: Vec<String>,
}

/// Link between the domain and the Android App (Digital Asset Links)
///
/// Android offers passkeys of the domain only to the apps listed here. Without a configured certificate the list is
/// empty.
#[utoipa::path(
    get,
    path = "/.well-known/assetlinks.json",
    security(()),
    responses((status = 200, description = "Linked apps", body = Vec<AssetLink>))
)]
pub async fn get_asset_links(State(state): State<AppState>) -> Json<Vec<AssetLink>> {
    let link = state.passkeys.as_ref().map(|passkeys| AssetLink {
        relation: [PASSKEY_RELATION],
        target: AssetLinkTarget {
            namespace: "android_app",
            package_name: ANDROID_PACKAGE_NAME,
            sha256_cert_fingerprints: passkeys
                .certificates()
                .iter()
                .map(ToString::to_string)
                .collect(),
        },
    });
    Json(link.into_iter().collect())
}
