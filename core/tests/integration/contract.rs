use std::path::Path;

use axum::http::StatusCode;
use private_cloud_core::api;
use serde_json::{Map, Value, json};

use crate::backup;
use crate::command_line::issue_recovery_code;
use crate::http::{send, send_json_with_token, unreachable_database};
use crate::sign_in::{SignedInAda, token};

/// Every other operation of the contract must need a Session.
const PUBLIC_OPERATIONS: [&str; 8] = [
    "GET /.well-known/assetlinks.json",
    "POST /recovery/begin",
    "POST /recovery/complete",
    "POST /setup/begin",
    "POST /setup/complete",
    "POST /sign-in/begin",
    "POST /sign-in/complete",
    "GET /status",
];

#[test]
fn contract_file_is_up_to_date() {
    let contract_file_path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../vertrag/openapi.yaml");
    let contract = std::fs::read_to_string(contract_file_path).unwrap();
    assert!(
        contract == api::openapi().to_yaml().unwrap(),
        "vertrag/openapi.yaml is out of date; run in core/: cargo run --example openapi > ../vertrag/openapi.yaml"
    );
}

#[tokio::test]
async fn only_the_public_operations_answer_without_a_session() {
    let contract = serde_json::to_value(api::openapi()).unwrap();
    let mut public_operations = Vec::new();
    for (path, operations) in contract["paths"].as_object().unwrap() {
        for method in operations.as_object().unwrap().keys() {
            let method = method.to_uppercase();
            let (status, body) = send(unreachable_database(), &method, path).await;
            if (status, &body["error"]) != (StatusCode::UNAUTHORIZED, &Value::from("not_signed_in"))
            {
                public_operations.push(format!("{method} {path}"));
            }
        }
    }
    assert_eq!(public_operations, PUBLIC_OPERATIONS);
}

/// A body with every required field that the contract names. An unknown field gets a text: if an operation refuses that,
/// `no_operation_creates_or_returns_a_code` fails, so that somebody adds a fitting value here.
fn example_body(contract: &Value, operation: &Value, code: &str) -> Value {
    let schema = &operation["requestBody"]["content"]["application/json"]["schema"];
    let Some(reference) = schema["$ref"].as_str() else {
        return Value::Null;
    };
    let schema = contract.pointer(reference.trim_start_matches('#')).unwrap();
    let fields = schema["required"].as_array().into_iter().flatten();
    Value::Object(Map::from_iter(fields.map(|field| {
        let field = field.as_str().unwrap();
        let value = match field {
            "name" => "Ada".into(),
            "code" => code.into(),
            "revisions" => json!([]),
            "password_id" => json!("00000000-0000-0000-0000-000000000000"),
            "provider" => backup::provider(json!({})),
            "settings" => backup::settings(json!({})),
            _ => "unknown".into(),
        };
        (field.to_owned(), value)
    })))
}

/// Codes exist only on the Pi. The database refuses that the API creates one; this test also covers a later operation
/// that gets around this, for example with a new privileged function. The completed ceremonies need a real passkey; the
/// helper `token` checks their answers in the other tests.
#[tokio::test]
async fn no_operation_creates_or_returns_a_code() {
    let ada = SignedInAda::new(Value::Null).await;
    let code = issue_recovery_code(&ada.test_database, "Ada").await;
    let stored_codes = async || -> String {
        ada.test_database
            .fetch_as_admin(
                "SELECT concat((SELECT json_agg(recovery_codes) FROM core.recovery_codes),
                               (SELECT json_agg(setup_code) FROM core.setup_code))",
            )
            .await
    };
    let codes_before = stored_codes().await;
    // So that the Core takes the example of `/backup/disk`.
    let disk =
        json!([{"id": "unknown", "name": "", "bytes": 0, "file_system": "ext4", "problem": null}]);
    ada.test_database
        .execute_as_admin(&format!("UPDATE core.backup_state SET disks = '{disk}'"))
        .await;

    let contract = serde_json::to_value(api::openapi()).unwrap();
    for (path, operations) in contract["paths"].as_object().unwrap() {
        for (method, operation) in operations.as_object().unwrap() {
            let name = format!("{method} {path}");
            // A new Session each time, because some operations end it.
            let session_token = token(&ada.sign_in(Value::Null).await.1);
            let body = example_body(&contract, operation, &code);
            let method = method.to_uppercase();
            let (_, answer) =
                send_json_with_token(&ada.core, &method, path, &session_token, &body).await;

            for refused in ["invalid_input", "not_signed_in", "unavailable"] {
                assert_ne!(answer["error"], refused, "{name} was not really tried");
            }
            let answer = answer.to_string();
            for shown_code in [&code, &code.replace('-', "")] {
                assert!(!answer.contains(shown_code), "{name}: {answer}");
            }
            assert_eq!(stored_codes().await, codes_before, "{name}");
        }
    }
}
