//! The Backup with its real image: the service, restic and the tools of Postgres. A file system in memory plays the USB
//! disk. `deploy/backup-test.sh` builds the image and runs these tests; `cargo test` alone leaves them out.

use std::fs::Permissions;
use std::net::TcpListener;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};

use serde_json::{Value, json};

use crate::backup::{SECRET_ACCESS_KEY, done, provider};
use crate::postgres::{TestDatabase, next_number, retry};
use crate::sign_in::SignedInAda;

const MOUNTS: &str = "/mounts";
const DISK: &str = "/mounts/disk";
const FOLDER: &str = "/mounts/disk/private-cloud";
/// The user `postgres` in the image.
const USER_ID: &str = "70";

fn image() -> String {
    std::env::var("BACKUP_IMAGE").expect("BACKUP_IMAGE names the image of the Backup")
}

fn docker(arguments: &[&str]) -> Output {
    Command::new("docker").args(arguments).output().unwrap()
}

fn docker_text(arguments: &[&str]) -> String {
    let output = docker(arguments);
    let error = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{error}");
    String::from_utf8(output.stdout).unwrap()
}

/// Ends with its value.
struct Container(String);

impl Container {
    fn start(arguments: &[&str]) -> Self {
        let name = format!(
            "private-cloud-backup-test-{}-{}",
            std::process::id(),
            next_number()
        );
        docker_text(&[&["run", "--detach", "--name", &name], arguments].concat());
        Self(name)
    }

    fn sh(&self, script: &str) -> String {
        docker_text(&["exec", &self.0, "sh", "-c", script])
    }

    fn log(&self) -> String {
        let output = docker(&["logs", &self.0]);
        String::from_utf8([output.stdout, output.stderr].concat()).unwrap()
    }
}

impl Drop for Container {
    fn drop(&mut self) {
        docker(&["rm", "--force", "--volumes", &self.0]);
    }
}

/// The USB disk. Its container keeps the file system alive and looks into it.
struct Disk {
    container: Container,
    volume: String,
}

impl Disk {
    fn new() -> Self {
        let volume = format!(
            "private-cloud-backup-test-{}-{}",
            std::process::id(),
            next_number()
        );
        docker_text(&[
            "volume",
            "create",
            "--opt",
            "type=tmpfs",
            "--opt",
            "device=tmpfs",
            "--opt",
            &format!("o=uid={USER_ID},mode=700"),
            &volume,
        ]);
        let container = Container::start(&[
            "--volume",
            &format!("{volume}:{DISK}"),
            "--entrypoint",
            "sleep",
            &image(),
            "infinity",
        ]);
        container.sh(&format!("mkdir {FOLDER}"));
        Self { container, volume }
    }

    fn mount(&self) -> [String; 2] {
        ["--volume".to_owned(), format!("{}:{DISK}", self.volume)]
    }

    /// Runs restic as the owner of the password would.
    fn restic(&self, password: &str, arguments: &str) -> String {
        docker_text(&[
            "exec",
            "--env",
            &format!("RESTIC_PASSWORD={password}"),
            &self.container.0,
            "sh",
            "-c",
            &format!("restic --no-cache --repo {FOLDER} {arguments}"),
        ])
    }

    fn snapshot_count(&self, password: &str) -> usize {
        let snapshots: Value =
            serde_json::from_str(&self.restic(password, "snapshots --json")).unwrap();
        snapshots.as_array().unwrap().len()
    }
}

impl Drop for Disk {
    fn drop(&mut self) {
        docker(&["rm", "--force", &self.container.0]);
        docker(&["volume", "rm", &self.volume]);
    }
}

const BUCKET: &str = "backup";
/// Of the S3 server
const ROOT_USER: &str = "root-of-the-provider";
/// The rights that the guide in `deploy/README.md` names. This server lets a key with the right to delete also delete
/// versions, so here it takes a refusal.
const KEY_RIGHTS: &str = r#"{"Version": "2012-10-17", "Statement": [
  {"Effect": "Allow", "Action": ["s3:ListBucket", "s3:GetBucketLocation"], "Resource": "arn:aws:s3:::*"},
  {"Effect": "Allow", "Action": ["s3:GetObject", "s3:PutObject", "s3:DeleteObject"], "Resource": "arn:aws:s3:::*/private-cloud/*"},
  {"Effect": "Deny", "Action": ["s3:DeleteObjectVersion"], "Resource": "arn:aws:s3:::*"}]}"#;
const S3_IMAGE: &str = "bitnamilegacy/minio:2025.7.23-debian-12-r5@sha256:6dabb4a2088c9a79908de3bc05f4586c23ad2182c8908e7e3acbf61c1467fb20";

/// An S3 server with a certificate of its own.
struct Provider {
    container: Container,
    port: u16,
    certificates: PathBuf,
}

impl Provider {
    async fn start() -> Self {
        let certificates = std::env::temp_dir().join(format!(
            "private-cloud-backup-test-{}-{}",
            std::process::id(),
            next_number()
        ));
        std::fs::create_dir(&certificates).unwrap();
        let created = Command::new("openssl")
            .args([
                "req",
                "-x509",
                "-newkey",
                "ec",
                "-pkeyopt",
                "ec_paramgen_curve:prime256v1",
                "-nodes",
                "-days",
                "1",
            ])
            .args([
                "-subj",
                "/CN=localhost",
                "-addext",
                "subjectAltName=DNS:localhost",
            ])
            .args(["-keyout", "private.key", "-out", "public.crt"])
            .current_dir(&certificates)
            .output()
            .unwrap();
        assert!(created.status.success());
        for name in ["private.key", "public.crt"] {
            std::fs::set_permissions(certificates.join(name), Permissions::from_mode(0o644))
                .unwrap();
        }
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        drop(listener);
        let container = Container::start(&[
            "--network",
            "host",
            "--volume",
            &format!("{}:/certificates:ro", certificates.display()),
            "--env",
            &format!("MINIO_ROOT_USER={ROOT_USER}"),
            "--env",
            &format!("MINIO_ROOT_PASSWORD={SECRET_ACCESS_KEY}"),
            "--entrypoint",
            "minio",
            S3_IMAGE,
            "server",
            "/tmp/data",
            "--certs-dir",
            "/certificates",
            "--address",
            &format!("127.0.0.1:{port}"),
        ]);
        let provider = Self {
            container,
            port,
            certificates,
        };
        retry("the S3 server answers", async || {
            let connect = format!("https://localhost:{port} {ROOT_USER} {SECRET_ACCESS_KEY}");
            let script = format!("mc --insecure alias set s3 {connect}");
            docker(&["exec", &provider.container.0, "sh", "-c", &script])
                .status
                .success()
                .then_some(())
        })
        .await;
        provider.mc(&format!("mb --with-versioning s3/{BUCKET}"));
        provider.mc("mb s3/without-versions");
        provider
            .container
            .sh(&format!("echo '{KEY_RIGHTS}' > /tmp/rights.json"));
        provider.mc("admin policy create s3 backup /tmp/rights.json");
        provider.mc(&format!("admin user add s3 backup-key {SECRET_ACCESS_KEY}"));
        provider.mc("admin policy attach s3 backup --user backup-key");
        provider
    }

    fn mc(&self, arguments: &str) -> String {
        self.container.sh(&format!("mc --insecure {arguments}"))
    }

    /// What the Admin enters.
    fn settings(&self, changes: Value) -> Value {
        let mut settings = provider(json!({
            "endpoint": format!("https://localhost:{}", self.port), "region": "us-east-1", "bucket": BUCKET,
        }));
        for (name, value) in changes.as_object().unwrap() {
            settings[name] = value.clone();
        }
        settings
    }

    /// The service trusts the certificate.
    fn trust(&self) -> Vec<String> {
        vec![
            "--volume".to_owned(),
            format!(
                "{}:/provider.crt:ro",
                self.certificates.join("public.crt").display()
            ),
            "--env".to_owned(),
            "SSL_CERT_FILE=/provider.crt".to_owned(),
        ]
    }

    /// Runs restic as the owner of the password would, with the key of the Backup.
    fn restic(&self, password: &str, arguments: &str) -> String {
        let environment = [
            format!("RESTIC_PASSWORD={password}"),
            format!(
                "RESTIC_REPOSITORY=s3:https://localhost:{}/{BUCKET}/private-cloud",
                self.port
            ),
            "AWS_ACCESS_KEY_ID=backup-key".to_owned(),
            format!("AWS_SECRET_ACCESS_KEY={SECRET_ACCESS_KEY}"),
        ];
        let mut command = vec![
            "run".to_owned(),
            "--rm".to_owned(),
            "--network".to_owned(),
            "host".to_owned(),
        ];
        command.extend(self.trust());
        command.extend(
            environment
                .into_iter()
                .flat_map(|variable| ["--env".to_owned(), variable]),
        );
        command.extend(["--entrypoint", "sh", &image(), "-c"].map(str::to_owned));
        command.push(format!(
            "restic --no-cache --no-lock --option s3.bucket-lookup=path {arguments}"
        ));
        docker_text(&command.iter().map(String::as_str).collect::<Vec<_>>())
    }

    fn snapshot_count(&self, password: &str) -> usize {
        let snapshots: Value =
            serde_json::from_str(&self.restic(password, "snapshots --json")).unwrap();
        snapshots.as_array().unwrap().len()
    }
}

impl Drop for Provider {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.certificates);
    }
}

/// The service as in `deploy/docker-compose.yml`.
fn start_service(test_database: &TestDatabase, additions: &[String]) -> Container {
    let database_url = format!("CORE_BACKUP_DATABASE_URL={}", test_database.backup_url());
    let folder = format!("CORE_BACKUP_FOLDER={FOLDER}");
    let mounts = format!("CORE_BACKUP_MOUNTS={MOUNTS}");
    let image = image();
    let mut arguments = vec![
        "--network",
        "host",
        "--read-only",
        "--cap-drop",
        "ALL",
        "--tmpfs",
        "/tmp",
        "--env",
        &database_url,
        "--env",
        &folder,
        "--env",
        &mounts,
    ];
    arguments.extend(additions.iter().map(String::as_str));
    arguments.push(&image);
    Container::start(&arguments)
}

impl SignedInAda {
    async fn wait_for_disk(&self) {
        retry("the service reports the disk", async || {
            (self.backup().await["disk_configured"] == true).then_some(())
        })
        .await;
    }

    /// The Backup after a run that started after `earlier` was read.
    async fn finished_run(&self, earlier: &Value) -> Value {
        retry("the run ends", async || {
            let backup = self.backup().await;
            let is_new = ["disk", "s3"]
                .iter()
                .any(|target| backup[target]["last_run_at"] != earlier[target]["last_run_at"]);
            (is_new && backup["is_running"] == false).then_some(backup)
        })
        .await
    }

    /// Enters the provider and returns the result of its check.
    async fn checked_provider(&self, provider: &Value, secret_access_key: &str) -> Value {
        assert_eq!(self.set_provider(provider, secret_access_key).await, done());
        retry("the provider is checked", async || {
            let check = self.backup().await["provider_check"].clone();
            (check["state"] != "pending").then_some(check)
        })
        .await
    }

    async fn back_up_now(&self) -> Value {
        // The times have seconds, and the next run must have another one.
        tokio::time::sleep(std::time::Duration::from_secs(1)).await;
        let earlier = self.backup().await;
        let (status, body) =
            crate::http::send_with_token(&self.core, "POST", "/backup/run", &self.token).await;
        assert_eq!((status, body), done());
        self.finished_run(&earlier).await
    }
}

fn assert_success(status: &Value) {
    assert_eq!(status["error"], Value::Null, "{status}");
    assert_eq!(status["last_run_at"], status["last_success_at"], "{status}");
}

#[tokio::test]
#[ignore = "needs the image of the Backup: deploy/backup-test.sh"]
async fn service_backs_up_to_the_disk_and_removes_old_backups() {
    let ada = SignedInAda::new(Value::Null).await;
    let disk = Disk::new();
    let service = start_service(&ada.test_database, &disk.mount());
    ada.wait_for_disk().await;
    // What every process gets as arguments during the first run
    let arguments = Command::new("docker")
        .args(["exec", &service.0, "sh", "-c"])
        .arg("for _ in $(seq 400); do cat /proc/[0-9]*/cmdline 2>/dev/null; sleep 0.05; done | tr '\\0' ' '")
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();

    let password = ada.set_backup_password().await;
    let earlier = ada.backup().await;
    let on = json!({"enabled": true, "disk_enabled": true, "keep_days": 1, "keep_weeks": 0, "keep_months": 0});
    assert_eq!(ada.change_settings(on.clone()).await, done());
    // Without a request: the last planned time counts as missed.
    let backup = ada.finished_run(&earlier).await;
    assert_success(&backup["disk"]);
    assert_eq!(backup["password"], "in_use");
    assert_eq!(disk.snapshot_count(&password), 1);
    disk.restic(&password, "check --read-data");

    assert_success(&ada.back_up_now().await["disk"]);
    assert_eq!(
        disk.snapshot_count(&password),
        1,
        "the older one of the same day is removed"
    );

    // A failed run removes nothing.
    disk.container.sh(&format!(
        "chmod 500 {FOLDER}/data {FOLDER}/data/* {FOLDER}/snapshots {FOLDER}/index"
    ));
    let failed = ada.back_up_now().await;
    assert_eq!(failed["disk"]["error"], "target_failed");
    assert_ne!(
        failed["disk"]["last_success_at"],
        failed["disk"]["last_run_at"]
    );
    disk.container.sh(&format!("chmod -R 700 {FOLDER}"));
    assert_eq!(disk.snapshot_count(&password), 1);
    assert_success(&ada.back_up_now().await["disk"]);

    let arguments = String::from_utf8(arguments.wait_with_output().unwrap().stdout).unwrap();
    assert!(arguments.contains("restic") && arguments.contains("pg_dump"));
    let log = service.log();
    for secret in [&password, "only-for-tests", "postgres://", "Ada", FOLDER] {
        assert!(!log.contains(secret), "{secret}: {log}");
    }
    for secret in [&password, "only-for-tests"] {
        assert!(!arguments.contains(secret), "an argument contains a secret");
    }
    // Nothing readable stays behind, neither on the disk nor beside the service.
    service.sh("test ! -e /var/lib/private-cloud-backup/dump");
    assert_eq!(
        disk.container.sh(&format!("grep -rl Ada {FOLDER} || true")),
        ""
    );
}

#[tokio::test]
#[ignore = "needs the image of the Backup: deploy/backup-test.sh"]
async fn missing_disk_fails_and_nothing_is_written_instead() {
    let ada = SignedInAda::new(Value::Null).await;
    ada.set_backup_password().await;
    // The mount point is there, and it is writable. Only the disk is missing.
    let mounts = ["--tmpfs".to_owned(), format!("{MOUNTS}:uid={USER_ID}")];
    let service = start_service(&ada.test_database, &mounts);
    service.sh(&format!("mkdir {DISK}"));
    ada.wait_for_disk().await;
    let earlier = ada.backup().await;
    assert_eq!(
        ada.change_settings(json!({"enabled": true, "disk_enabled": true}))
            .await,
        done()
    );
    let missing = json!("disk_missing");
    assert_eq!(ada.finished_run(&earlier).await["disk"]["error"], missing);
    assert_eq!(service.sh(&format!("ls {DISK}")), "");

    // The folder is there too, but on the system disk.
    service.sh(&format!("mkdir {FOLDER}"));
    assert_eq!(ada.back_up_now().await["disk"]["error"], missing);
    assert_eq!(service.sh(&format!("ls {FOLDER}")), "");
}

#[tokio::test]
#[ignore = "needs the image of the Backup: deploy/backup-test.sh"]
async fn interrupted_run_is_repeated() {
    let ada = SignedInAda::new(Value::Null).await;
    let password = ada.set_backup_password().await;
    ada.test_database
        .execute_as_admin(
            "UPDATE core.backup_settings SET enabled = true, disk_enabled = true;
             UPDATE core.backup_state SET run_started_at = now(), run_finished_at = NULL",
        )
        .await;
    let disk = Disk::new();
    let _service = start_service(&ada.test_database, &disk.mount());
    let backup = retry("the repeated run ends", async || {
        let backup = ada.backup().await;
        (backup["disk"]["last_success_at"] != Value::Null).then_some(backup)
    })
    .await;
    assert_success(&backup["disk"]);
    assert_eq!(disk.snapshot_count(&password), 1);
}

#[tokio::test]
#[ignore = "needs the image of the Backup: deploy/backup-test.sh"]
async fn repository_with_another_password_stays_as_it_is() {
    let ada = SignedInAda::new(Value::Null).await;
    ada.set_backup_password().await;
    let disk = Disk::new();
    disk.restic("another", "init");
    let _service = start_service(&ada.test_database, &disk.mount());
    ada.wait_for_disk().await;
    let earlier = ada.backup().await;
    assert_eq!(
        ada.change_settings(json!({"enabled": true, "disk_enabled": true}))
            .await,
        done()
    );
    assert_eq!(
        ada.finished_run(&earlier).await["disk"]["error"],
        "wrong_password"
    );
    assert_eq!(disk.snapshot_count("another"), 0);
}

#[tokio::test]
#[ignore = "needs the image of the Backup: deploy/backup-test.sh"]
async fn check_of_the_provider_names_the_cause() {
    let ada = SignedInAda::new(Value::Null).await;
    let provider = Provider::start().await;
    let service = start_service(&ada.test_database, &provider.trust());
    let failed = |error: &str| json!({"state": "failed", "error": error, "keeps_versions": null, "key_deletes_versions": null});
    let passed = |keeps_versions: bool, key_deletes_versions: bool| {
        json!({
            "state": "passed", "error": null, "keeps_versions": keeps_versions,
            "key_deletes_versions": key_deletes_versions,
        })
    };
    for (changes, secret_access_key, expected) in [
        (json!({}), SECRET_ACCESS_KEY, passed(true, false)),
        (
            json!({"access_key_id": ROOT_USER}),
            SECRET_ACCESS_KEY,
            passed(true, true),
        ),
        (
            json!({"bucket": "without-versions"}),
            SECRET_ACCESS_KEY,
            passed(false, false),
        ),
        (
            json!({"endpoint": "https://localhost:1"}),
            SECRET_ACCESS_KEY,
            failed("unreachable"),
        ),
        (
            json!({"bucket": "unknown", "access_key_id": ROOT_USER}),
            SECRET_ACCESS_KEY,
            failed("unknown_bucket"),
        ),
        (
            json!({"access_key_id": "unknown"}),
            SECRET_ACCESS_KEY,
            failed("wrong_key"),
        ),
        (json!({}), "wrong\"secret\\", failed("wrong_key")),
        (
            json!({"folder": "foreign"}),
            SECRET_ACCESS_KEY,
            failed("missing_rights"),
        ),
    ] {
        let check = ada
            .checked_provider(&provider.settings(changes.clone()), secret_access_key)
            .await;
        assert_eq!(check, expected, "{changes}");
    }
    let log = service.log();
    for secret in [SECRET_ACCESS_KEY, "localhost", "backup-key"] {
        assert!(!log.contains(secret), "{log}");
    }
}

#[tokio::test]
#[ignore = "needs the image of the Backup: deploy/backup-test.sh"]
async fn one_target_goes_on_without_the_other() {
    let ada = SignedInAda::new(Value::Null).await;
    let password = ada.set_backup_password().await;
    let disk = Disk::new();
    let provider = Provider::start().await;
    let service = start_service(
        &ada.test_database,
        &[&disk.mount()[..], &provider.trust()].concat(),
    );
    ada.wait_for_disk().await;
    let check = ada
        .checked_provider(&provider.settings(json!({})), SECRET_ACCESS_KEY)
        .await;
    assert_eq!(check["state"], "passed");
    let earlier = ada.backup().await;
    let on = json!({
        "enabled": true, "disk_enabled": true, "s3_enabled": true, "keep_days": 1, "keep_weeks": 0, "keep_months": 0,
    });
    assert_eq!(ada.change_settings(on).await, done());
    let backup = ada.finished_run(&earlier).await;
    assert_success(&backup["disk"]);
    assert_success(&backup["s3"]);
    // The key cannot delete a version, but old Backups go all the same.
    assert_success(&ada.back_up_now().await["s3"]);
    assert_eq!(provider.snapshot_count(&password), 1);
    provider.restic(&password, "check --read-data");

    // Without the disk
    disk.container.sh(&format!("mv {FOLDER} {FOLDER}-away"));
    let backup = ada.back_up_now().await;
    assert_eq!(backup["disk"]["error"], "disk_missing");
    assert_success(&backup["s3"]);
    disk.container.sh(&format!("mv {FOLDER}-away {FOLDER}"));

    // Without the provider
    docker_text(&["stop", "--time", "1", &provider.container.0]);
    let backup = ada.back_up_now().await;
    assert_success(&backup["disk"]);
    assert_eq!(backup["s3"]["error"], "target_failed");
    docker_text(&["start", &provider.container.0]);
    let backup = ada.back_up_now().await;
    assert_success(&backup["disk"]);
    assert_success(&backup["s3"]);
    let log = service.log();
    for secret in [SECRET_ACCESS_KEY, "localhost", "backup-key", &password] {
        assert!(!log.contains(secret), "{log}");
    }
}

/// The provider is the only target, and the Pi loses its power during the second upload.
#[tokio::test]
#[ignore = "needs the image of the Backup: deploy/backup-test.sh"]
async fn broken_off_upload_leaves_the_older_backup_readable() {
    let ada = SignedInAda::new(Value::Null).await;
    let password = ada.set_backup_password().await;
    let provider = Provider::start().await;
    let service = start_service(&ada.test_database, &provider.trust());
    ada.checked_provider(&provider.settings(json!({})), SECRET_ACCESS_KEY)
        .await;
    let earlier = ada.backup().await;
    assert_eq!(earlier["disk_configured"], true);
    assert_eq!(
        ada.change_settings(json!({"enabled": true, "s3_enabled": true}))
            .await,
        done()
    );
    assert_success(&ada.finished_run(&earlier).await["s3"]);

    ada.test_database
        .execute_as_admin(
            "CREATE TABLE core.ballast AS
               SELECT sha512(random()::text::bytea) AS content FROM generate_series(1, 1000000)",
        )
        .await;
    let (status, _) =
        crate::http::send_with_token(&ada.core, "POST", "/backup/run", &ada.token).await;
    assert_eq!(status, axum::http::StatusCode::NO_CONTENT);
    let packs = || {
        provider
            .mc(&format!("find s3/{BUCKET}/private-cloud/data"))
            .lines()
            .count()
    };
    let packs_before = packs();
    retry("the upload has begun", async || {
        (packs() > packs_before).then_some(())
    })
    .await;
    docker_text(&["kill", &service.0]);
    assert_eq!(ada.backup().await["is_running"], true);
    assert_eq!(provider.snapshot_count(&password), 1);
    provider.restic(&password, "check --read-data");

    let earlier = ada.backup().await;
    let _service = start_service(&ada.test_database, &provider.trust());
    let backup = retry("the repeated run ends", async || {
        let backup = ada.backup().await;
        (backup["is_running"] == false && backup["s3"]["error"] == Value::Null).then_some(backup)
    })
    .await;
    assert_success(&backup["s3"]);
    assert_ne!(
        backup["s3"]["last_success_at"],
        earlier["s3"]["last_success_at"]
    );
}
