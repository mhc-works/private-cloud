//! The Backup with its real image: the service, restic and the tools of Postgres. A file system in memory plays the USB
//! disk. `deploy/backup-test.sh` builds the image and runs these tests; `cargo test` alone leaves them out.

use std::fs::Permissions;
use std::io::Write;
use std::net::TcpListener;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use serde_json::{Value, json};

use crate::backup::{SECRET_ACCESS_KEY, done, provider};
use crate::postgres::{TestDatabase, next_number, retry};
use crate::sign_in::{SignedInAda, token};
use crate::sync::{new_id, revision};

const MOUNTS: &str = "/mounts";
const DISK: &str = "/mounts/disk";
const FOLDER: &str = "/mounts/disk/private-cloud";
/// The user `postgres` in the image.
const USER_ID: &str = "70";
const DISK_SIZE: &str = "64m";
/// What else lies on the disk, outside the folder of the Backup: so much that less than 10 % stays free.
const FOREIGN_FILE: &str = "/mounts/disk/foreign";
const FILL_DISK: &str = "head -c 60m /dev/zero >";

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
            &format!("o=size={DISK_SIZE},uid={USER_ID},mode=700"),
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

    /// Gives the newest Backup a time in the past.
    fn make_older(&self, password: &str) {
        self.restic(password, MAKE_OLDER);
    }

    fn snapshot_count(&self, password: &str) -> usize {
        let snapshots: Value =
            serde_json::from_str(&self.restic(password, "snapshots --no-lock --json")).unwrap();
        snapshots.as_array().unwrap().len()
    }
}

impl Drop for Disk {
    fn drop(&mut self) {
        docker(&["rm", "--force", &self.container.0]);
        docker(&["volume", "rm", &self.volume]);
    }
}

const MAKE_OLDER: &str = "rewrite --forget --new-time '2026-01-15 01:00:00' latest";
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

/// A directory with a new certificate for `localhost` and its key.
fn certificates() -> PathBuf {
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
        std::fs::set_permissions(certificates.join(name), Permissions::from_mode(0o644)).unwrap();
    }
    certificates
}

/// The service trusts the certificate.
fn trust(certificates: &Path) -> Vec<String> {
    vec![
        "--volume".to_owned(),
        format!(
            "{}:/server.crt:ro",
            certificates.join("public.crt").display()
        ),
        "--env".to_owned(),
        "SSL_CERT_FILE=/server.crt".to_owned(),
    ]
}

fn free_port() -> u16 {
    TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

/// As in `deploy/docker-compose.yml`.
const NGINX_IMAGE: &str = "nginx:1.27-alpine";

/// Plays Healthchecks: an `https` server that writes down each request with the length of its body.
struct Healthchecks {
    container: Container,
    port: u16,
    certificates: PathBuf,
}

impl Healthchecks {
    async fn start() -> Self {
        let certificates = certificates();
        let port = free_port();
        let configuration = format!(
            "log_format signal 'signal $request_method $request_uri $content_length';
             server {{
               listen 127.0.0.1:{port} ssl;
               ssl_certificate /certificates/public.crt;
               ssl_certificate_key /certificates/private.key;
               access_log /dev/stdout signal;
               location /moved {{ return 302 https://localhost:{port}/followed; }}
               location / {{ return 200; }}
             }}"
        );
        std::fs::write(certificates.join("default.conf"), configuration).unwrap();
        let container = Container::start(&[
            "--network",
            "host",
            "--volume",
            &format!("{}:/certificates:ro", certificates.display()),
            "--volume",
            &format!(
                "{}:/etc/nginx/conf.d/default.conf:ro",
                certificates.join("default.conf").display()
            ),
            NGINX_IMAGE,
        ]);
        let healthchecks = Self {
            container,
            port,
            certificates,
        };
        retry("the server of the signals answers", async || {
            std::net::TcpStream::connect(("127.0.0.1", port)).ok()
        })
        .await;
        healthchecks
    }

    fn address(&self, path: &str) -> String {
        format!("https://localhost:{}/{path}", self.port)
    }

    /// Method, path and length of the body of each request, in their order.
    fn signals(&self) -> Vec<String> {
        self.container
            .log()
            .lines()
            .filter_map(|line| line.strip_prefix("signal ").map(str::to_owned))
            .collect()
    }

    async fn wait_for(&self, signals: &[&str]) {
        retry(&format!("{signals:?}"), async || {
            (self.signals() == signals).then_some(())
        })
        .await;
    }
}

impl Drop for Healthchecks {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.certificates);
    }
}

/// An S3 server with a certificate of its own.
struct Provider {
    container: Container,
    port: u16,
    certificates: PathBuf,
}

impl Provider {
    async fn start() -> Self {
        let certificates = certificates();
        let port = free_port();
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

    fn trust(&self) -> Vec<String> {
        trust(&self.certificates)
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

/// The command of the Admin, who types `input`. Returns whether it succeeded and what it printed.
fn restore(test_database: &TestDatabase, additions: &[String], input: &[&str]) -> (bool, String) {
    let database_url = format!("CORE_MIGRATION_DATABASE_URL={}", test_database.admin_url());
    let folder = format!("CORE_BACKUP_FOLDER={FOLDER}");
    let mounts = format!("CORE_BACKUP_MOUNTS={MOUNTS}");
    let mut command = Command::new("docker")
        .args([
            "run",
            "--rm",
            "--interactive",
            "--network",
            "host",
            "--read-only",
            "--cap-drop",
            "ALL",
        ])
        .args([
            "--tmpfs",
            "/tmp",
            "--env",
            &database_url,
            "--env",
            &folder,
            "--env",
            &mounts,
        ])
        .args(additions)
        .args([&image(), "restore"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = command.stdin.take().unwrap();
    stdin
        .write_all((input.join("\n") + "\n").as_bytes())
        .unwrap();
    drop(stdin);
    let output = command.wait_with_output().unwrap();
    let printed = String::from_utf8([output.stdout, output.stderr].concat()).unwrap();
    for secret in [SECRET_ACCESS_KEY, "only-for-tests", "postgres://"] {
        assert!(!printed.contains(secret), "{printed}");
    }
    (output.status.success(), printed)
}

fn assert_refused((is_restored, printed): (bool, String), error_kind: &str) {
    assert!(!is_restored, "{printed}");
    // After a question without a line break
    let last_line = printed.lines().last().unwrap();
    let last_event = &last_line[last_line.find('{').unwrap()..];
    let last_event: Value = serde_json::from_str(last_event).unwrap();
    assert_eq!(last_event["error_kind"], error_kind, "{printed}");
}

/// Everything that a restore must bring back.
async fn data(test_database: &TestDatabase) -> Vec<Value> {
    let mut data = Vec::new();
    for table in [
        "users",
        "setup",
        "passkeys",
        "change_counters",
        "items",
        "revisions",
        "conflict_versions",
    ] {
        let rows: Value = test_database
            .fetch_as_admin(&format!(
                "SELECT coalesce(jsonb_agg(t ORDER BY t::text), '[]') FROM core.{table} t"
            ))
            .await;
        assert_ne!(
            rows,
            json!([]),
            "{table} is empty, so the test shows nothing"
        );
        data.push(rows);
    }
    data
}

async fn data_state(test_database: &TestDatabase) -> String {
    test_database
        .fetch_as_admin("SELECT id::text FROM core.data_state")
        .await
}

impl SignedInAda {
    /// A Checklist with an open Conflict: two devices changed its title.
    async fn add_conflict(&self) {
        let item_id = new_id();
        let first = revision(&item_id, None, r#"{"title": "Trip", "entries": []}"#);
        let revisions = json!({"revisions": [
            &first,
            revision(&item_id, Some(&first), r#"{"title": "Trip to Rome", "entries": []}"#),
            revision(&item_id, Some(&first), r#"{"title": "Trip to Oslo", "entries": []}"#),
        ]});
        let (_, answer) = crate::http::send_json_with_token(
            &self.core,
            "POST",
            "/sync/push",
            &self.token,
            &revisions,
        )
        .await;
        assert_eq!(answer["results"][2]["outcome"], "conflict", "{answer}");
    }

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
        self.answered_check().await
    }

    async fn answered_check(&self) -> Value {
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

    // A second service waits, so there is never more than one run.
    let second_service = start_service(&ada.test_database, &disk.mount());

    disk.make_older(&password);
    assert_success(&ada.back_up_now().await["disk"]);
    assert_eq!(disk.snapshot_count(&password), 1, "the old one is removed");
    assert!(!second_service.log().contains("is running"));
    // These settings keep one day, but the last seven days always stay.
    assert_success(&ada.back_up_now().await["disk"]);
    assert_eq!(disk.snapshot_count(&password), 2);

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
    assert_eq!(disk.snapshot_count(&password), 2);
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
    // The dump names this table. A short text would also appear by chance in encrypted files.
    assert_eq!(
        disk.container
            .sh(&format!("grep -rl _sqlx_migrations {FOLDER} || true")),
        ""
    );
}

#[tokio::test]
#[ignore = "needs the image of the Backup: deploy/backup-test.sh"]
async fn full_disk_gets_no_backup_but_old_ones_are_removed() {
    let ada = SignedInAda::new(Value::Null).await;
    let password = ada.set_backup_password().await;
    let disk = Disk::new();
    let provider = Provider::start().await;
    let _service = start_service(
        &ada.test_database,
        &[&disk.mount()[..], &provider.trust()].concat(),
    );
    ada.wait_for_disk().await;
    ada.checked_provider(&provider.settings(json!({})), SECRET_ACCESS_KEY)
        .await;
    let fill = format!("{FILL_DISK} {FOREIGN_FILE}");
    let checksum = format!("sha256sum {FOREIGN_FILE}");
    disk.container.sh(&fill);
    let foreign = disk.container.sh(&checksum);
    let earlier = ada.backup().await;
    let on = json!({"enabled": true, "disk_enabled": true, "s3_enabled": true});
    assert_eq!(ada.change_settings(on).await, done());
    let backup = ada.finished_run(&earlier).await;
    assert_eq!(backup["disk"]["error"], "disk_full");
    assert_success(&backup["s3"]);
    assert_eq!(disk.container.sh(&format!("ls -A {FOLDER}")), "");
    assert_eq!(disk.container.sh(&checksum), foreign);

    // With room again the next run works.
    disk.container.sh(&format!("rm {FOREIGN_FILE}"));
    assert_success(&ada.back_up_now().await["disk"]);
    disk.make_older(&password);
    assert_success(&ada.back_up_now().await["disk"]);
    assert_eq!(disk.snapshot_count(&password), 2);

    // Without room the old Backup goes, and the one of the last seven days stays.
    disk.container.sh(&fill);
    let keep_little = json!({
        "enabled": true, "disk_enabled": true, "keep_days": 1, "keep_weeks": 0, "keep_months": 0,
    });
    assert_eq!(ada.change_settings(keep_little).await, done());
    assert_eq!(ada.back_up_now().await["disk"]["error"], "disk_full");
    assert_eq!(disk.snapshot_count(&password), 1);
    assert_eq!(disk.container.sh(&checksum), foreign);
}

/// The exchange with the disk helper. This plays the helper and systemd; `deploy/disk-test.sh` tests the real ones.
struct Helper(PathBuf);

impl Helper {
    fn new() -> Self {
        let directory = std::env::temp_dir().join(format!(
            "private-cloud-backup-test-{}-{}",
            std::process::id(),
            next_number()
        ));
        for name in ["state", "requests", "mounts"] {
            std::fs::create_dir_all(directory.join(name)).unwrap();
        }
        std::fs::set_permissions(directory.join("requests"), Permissions::from_mode(0o777))
            .unwrap();
        Self(directory)
    }

    fn mount(&self) -> Vec<String> {
        [
            ("state", "/var/lib/private-cloud-disk:ro"),
            ("requests", "/var/lib/private-cloud-disk-backup-request"),
            ("mounts", MOUNTS),
        ]
        .iter()
        .flat_map(|(name, target)| {
            [
                "--volume".to_owned(),
                format!("{}:{target}", self.0.join(name).display()),
            ]
        })
        .collect()
    }

    fn write_list(&self, list: &str) {
        std::fs::write(self.0.join("state/disks"), list).unwrap();
    }

    async fn request(&self, name: &str) -> String {
        retry("the service sends a request", async || {
            std::fs::read_to_string(self.0.join("requests").join(name)).ok()
        })
        .await
    }

    fn take(&self, id: &str) {
        let _ = std::fs::remove_file(self.0.join("state/device"));
        std::os::unix::fs::symlink(
            format!("/dev/disk/by-uuid/{id}"),
            self.0.join("state/device"),
        )
        .unwrap();
        std::fs::write(self.0.join("state/chosen"), id).unwrap();
    }

    fn prepare_folder(&self) {
        std::fs::write(self.0.join("mounts/folder-ready"), "").unwrap();
    }

    fn assert_no_request(&self) {
        let requests = std::fs::read_dir(self.0.join("requests")).unwrap();
        assert_eq!(requests.count(), 0, "a request outlives its answer");
    }
}

impl Drop for Helper {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

impl SignedInAda {
    async fn choose_disk(&self, id: &str) {
        let choice = self.change("PUT", "/backup/disk", json!({"id": id})).await;
        assert_eq!(choice, done());
    }

    async fn answered_disk_request(&self) -> Value {
        retry("the request about the disk is answered", async || {
            let backup = self.backup().await;
            (backup["disk_choice"]["is_pending"] == false).then_some(backup)
        })
        .await
    }
}

#[tokio::test]
#[ignore = "needs the image of the Backup: deploy/backup-test.sh"]
async fn choice_of_the_admin_reaches_the_disk_helper() {
    let (first, second) = (
        "01234567-89ab-cdef-0123-456789abcdef",
        "11234567-89ab-cdef-0123-456789abcdef",
    );
    let both =
        format!("{first}\tFirst\t64000000\text4\tok\n{second}\tSecond\t64000000\text4\tok\n");
    let ada = SignedInAda::new(Value::Null).await;
    let helper = Helper::new();
    let disk = Disk::new();
    // Left over from a service that broke off
    std::fs::write(helper.0.join("requests/choice"), second).unwrap();
    let service = start_service(
        &ada.test_database,
        &[&helper.mount()[..], &disk.mount()].concat(),
    );

    let (status, _) =
        crate::http::send_with_token(&ada.core, "POST", "/backup/disks/reload", &ada.token).await;
    assert_eq!(status, axum::http::StatusCode::NO_CONTENT);
    assert_eq!(helper.request("reload").await, "");
    helper.write_list(&both);
    let backup = ada.answered_disk_request().await;
    assert_eq!(backup["disk_choice"]["error"], Value::Null);
    assert_eq!(backup["disk_choice"]["disks"][1]["name"], "Second");
    helper.assert_no_request();

    // The helper has noted the choice, but only the folder makes the target usable.
    ada.choose_disk(first).await;
    assert_eq!(helper.request("choice").await, first);
    helper.write_list(&both);
    helper.take(first);
    tokio::time::sleep(std::time::Duration::from_secs(1)).await;
    assert_eq!(ada.backup().await["disk_choice"]["is_pending"], true);
    helper.prepare_folder();
    let backup = ada.answered_disk_request().await;
    assert_eq!(backup["disk_configured"], true);
    assert_eq!(backup["disk_choice"]["error"], Value::Null);
    let chosen = &backup["disk_choice"]["chosen"];
    assert_eq!(
        (&chosen["name"], &chosen["is_connected"]),
        (&json!("First"), &json!(true))
    );
    let free_bytes = chosen["free_bytes"].as_i64().unwrap();
    assert!(free_bytes > 0 && free_bytes <= 64 << 20, "{free_bytes}");
    helper.assert_no_request();

    ada.set_backup_password().await;
    let earlier = ada.backup().await;
    let on = json!({"enabled": true, "disk_enabled": true});
    assert_eq!(ada.change_settings(on).await, done());
    helper.request("reload").await;
    helper.write_list(&both);
    let backup = ada.finished_run(&earlier).await;
    assert_success(&backup["disk"]);
    let free_afterwards = retry("the free space after the Backup", async || {
        let bytes = ada.backup().await["disk_choice"]["chosen"]["free_bytes"].as_i64()?;
        (bytes < free_bytes).then_some(bytes)
    })
    .await;
    assert!(free_afterwards > 0);

    // The disk was disconnected after the last list: nothing changes.
    ada.choose_disk(second).await;
    helper.request("choice").await;
    helper.write_list(&both.replace(second, "-"));
    let backup = ada.answered_disk_request().await;
    assert_eq!(backup["disk_choice"]["error"], "not_listed");
    assert_eq!(backup["disk_choice"]["chosen"]["id"], first);
    assert_success(&backup["disk"]);

    // A copy of the chosen disk is connected too, so nobody knows which one the Pi mounts.
    let (status, _) =
        crate::http::send_with_token(&ada.core, "POST", "/backup/run", &ada.token).await;
    assert_eq!(status, axum::http::StatusCode::NO_CONTENT);
    helper.request("reload").await;
    helper.write_list(&both.replace("ok", "id_not_unique"));
    let backup = retry("the run beside a copy fails", async || {
        let backup = ada.backup().await;
        (backup["disk"]["error"] == "disk_missing").then_some(backup)
    })
    .await;
    assert_eq!(backup["disk_choice"]["chosen"]["is_connected"], false);

    // Another choice whose folder is not ready: the disk that is mounted is not used.
    helper.write_list(&both);
    helper.take(second);
    let (status, _) =
        crate::http::send_with_token(&ada.core, "POST", "/backup/run", &ada.token).await;
    assert_eq!(status, axum::http::StatusCode::NO_CONTENT);
    helper.request("reload").await;
    helper.write_list(&both);
    let backup = retry("the run without a ready folder fails", async || {
        let backup = ada.backup().await;
        (backup["disk_choice"]["chosen"]["id"] == second
            && backup["disk"]["error"] == "disk_missing")
            .then_some(backup)
    })
    .await;
    assert_eq!(backup["disk_configured"], false);

    // Another disk has no results of the first one.
    helper.prepare_folder();
    let backup = retry("the service reports the other disk", async || {
        let backup = ada.backup().await;
        (backup["disk_configured"] == true).then_some(backup)
    })
    .await;
    assert_eq!(backup["disk"]["last_success_at"], Value::Null);
    assert_eq!(backup["disk_choice"]["chosen"]["free_bytes"], Value::Null);
    let log = service.log();
    for private in [first, second, "First", "Second"] {
        assert!(!log.contains(private), "{log}");
    }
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
    let earlier = ada.backup().await;
    assert_eq!(earlier["disk_configured"], false);
    // The Admin turned the disk on while there was one.
    ada.test_database
        .execute_as_admin("UPDATE core.backup_settings SET enabled = true, disk_enabled = true")
        .await;
    let missing = json!("disk_missing");
    let backup = ada.finished_run(&earlier).await;
    assert_eq!(backup["disk"]["error"], missing);
    assert_eq!(backup["password"], "confirmed", "nothing is encrypted yet");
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
    provider.restic(&password, MAKE_OLDER);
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
    // A check that failed only because of the connection does not stop the next Backup.
    let request =
        crate::http::send_with_token(&ada.core, "POST", "/backup/provider/check", &ada.token);
    assert_eq!(request.await, done());
    let check = ada.answered_check().await;
    assert_eq!(check["error"], "unreachable");
    docker_text(&["start", &provider.container.0]);
    let backup = ada.back_up_now().await;
    assert_success(&backup["disk"]);
    assert_success(&backup["s3"]);
    let log = service.log();
    for secret in [SECRET_ACCESS_KEY, "localhost", "backup-key", &password] {
        assert!(!log.contains(secret), "{log}");
    }
}

/// Only the start, the success and the failure of a run reach Healthchecks, without a body.
#[tokio::test]
#[ignore = "needs the image of the Backup: deploy/backup-test.sh"]
async fn healthchecks_hears_of_start_success_and_failure() {
    let ada = SignedInAda::new(Value::Null).await;
    ada.set_backup_password().await;
    let healthchecks = Healthchecks::start().await;
    // With a slash at the end, as somebody can paste it.
    let address = healthchecks.address("ping/");
    assert_eq!(ada.set_healthchecks(json!(address)).await, done());
    // A run that broke off, for example without power.
    ada.test_database
        .execute_as_admin(
            "UPDATE core.backup_settings SET enabled = true, disk_enabled = true;
             UPDATE core.backup_state SET run_started_at = now(), run_finished_at = NULL",
        )
        .await;
    let disk = Disk::new();
    let service = start_service(
        &ada.test_database,
        &[&disk.mount()[..], &trust(&healthchecks.certificates)].concat(),
    );
    let mut expected = vec!["GET /ping/fail -", "GET /ping/start -", "GET /ping -"];
    healthchecks.wait_for(&expected).await;
    assert_success(&ada.backup().await["disk"]);

    // A failed target
    disk.container.sh(&format!("mv {FOLDER} {FOLDER}-away"));
    assert_eq!(ada.back_up_now().await["disk"]["error"], "disk_missing");
    expected.extend(["GET /ping/start -", "GET /ping/fail -"]);
    healthchecks.wait_for(&expected).await;
    disk.container.sh(&format!("mv {FOLDER}-away {FOLDER}"));

    // A failed trial restore of this run, although the Backup itself is there
    ada.test_database
        .execute_as_admin(
            "UPDATE core.backup_targets SET last_trial_at = last_trial_at - interval '7 days'",
        )
        .await;
    disk.container.sh(&format!(
        "for file in $(find {FOLDER}/data -type f); do
           chmod 600 $file; dd if=/dev/urandom of=$file bs=1 seek=100 count=64 conv=notrunc 2>/dev/null
         done"
    ));
    let backup = ada.back_up_now().await;
    assert_eq!(backup["disk"]["trial_error"], "not_restorable");
    expected.extend(["GET /ping/start -", "GET /ping/fail -"]);
    healthchecks.wait_for(&expected).await;

    // No redirect is followed.
    let moved = healthchecks.address("moved");
    assert_eq!(ada.set_healthchecks(json!(moved)).await, done());
    ada.back_up_now().await;
    retry("the service warns", async || {
        service
            .log()
            .contains("healthchecks_unreachable")
            .then_some(())
    })
    .await;
    assert!(
        !healthchecks
            .signals()
            .iter()
            .any(|signal| signal.contains("followed"))
    );
    let log = service.log();
    for secret in ["localhost", "/ping", "/moved"] {
        assert!(!log.contains(secret), "{log}");
    }
}

/// A Healthchecks that takes the connection and never answers, and one that is not there.
#[tokio::test]
#[ignore = "needs the image of the Backup: deploy/backup-test.sh"]
async fn dead_healthchecks_leaves_the_backup_alone() {
    let ada = SignedInAda::new(Value::Null).await;
    ada.set_backup_password().await;
    // Connections wait in its queue: nobody accepts them.
    let hanging = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = hanging.local_addr().unwrap().port();
    let address = format!("https://localhost:{port}/ping");
    assert_eq!(ada.set_healthchecks(json!(address)).await, done());
    let disk = Disk::new();
    let service = start_service(&ada.test_database, &disk.mount());
    ada.wait_for_disk().await;
    let earlier = ada.backup().await;
    let on = json!({"enabled": true, "disk_enabled": true});
    assert_eq!(ada.change_settings(on).await, done());
    assert_success(&ada.finished_run(&earlier).await["disk"]);
    let given_up = async |count| {
        retry("the signals are given up", async || {
            let log = service.log();
            (log.matches("healthchecks_unreachable").count() == count).then_some(log)
        })
        .await
    };
    given_up(2).await;
    // A run without a trial restore is shorter than the wait for an answer.
    assert_success(&ada.back_up_now().await["disk"]);
    let log = given_up(4).await;
    let last_run = &log[log.rfind("a Backup starts").unwrap()..];
    // The run did not wait for the signal of its start.
    assert!(
        last_run.find("the Backup ended") < last_run.find("healthchecks_unreachable"),
        "{log}"
    );

    drop(hanging);
    assert_success(&ada.back_up_now().await["disk"]);
    assert!(!service.log().contains("localhost"), "{}", service.log());
}

/// Without power at every trial, the Pi must not start one run after the other.
#[tokio::test]
#[ignore = "needs the image of the Backup: deploy/backup-test.sh"]
async fn trial_that_always_breaks_off_does_not_repeat_the_run() {
    let ada = SignedInAda::new(Value::Null).await;
    ada.set_backup_password().await;
    ada.test_database
        .execute_as_admin(
            "UPDATE core.backup_settings SET enabled = true, disk_enabled = true;
             UPDATE core.backup_state SET run_started_at = now(), run_requested_at = now();
             UPDATE core.backup_targets SET last_run_at = now(), trial_error = 'interrupted'",
        )
        .await;
    let disk = Disk::new();
    let service = start_service(&ada.test_database, &disk.mount());
    retry("the service runs", async || {
        service.log().contains("is running").then_some(())
    })
    .await;
    // Longer than the service waits before it looks again
    tokio::time::sleep(std::time::Duration::from_secs(7)).await;
    assert!(!service.log().contains("a Backup starts"));
    assert_eq!(ada.backup().await["disk"]["trial_error"], "interrupted");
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
    assert_eq!(earlier["disk_configured"], false);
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

#[tokio::test]
#[ignore = "needs the image of the Backup: deploy/backup-test.sh"]
async fn core_comes_back_from_the_disk_and_from_the_provider() {
    let ada = SignedInAda::new(Value::Null).await;
    ada.add_conflict().await;
    crate::command_line::issue_recovery_code(&ada.test_database, "Ada").await;
    let password = ada.set_backup_password().await;
    let disk = Disk::new();
    let provider = Provider::start().await;
    let additions = [&disk.mount()[..], &provider.trust()].concat();
    let service = start_service(&ada.test_database, &additions);
    ada.wait_for_disk().await;
    ada.checked_provider(&provider.settings(json!({})), SECRET_ACCESS_KEY)
        .await;
    let earlier = ada.backup().await;
    let on = json!({"enabled": true, "disk_enabled": true, "s3_enabled": true});
    assert_eq!(ada.change_settings(on.clone()).await, done());
    let backup = ada.finished_run(&earlier).await;
    for target in ["disk", "s3"] {
        assert_success(&backup[target]);
        assert_eq!(backup[target]["trial_error"], Value::Null);
        assert_ne!(backup[target]["last_trial_success_at"], Value::Null);
    }
    let backed_up = data(&ada.test_database).await;
    let mut data_states = vec![data_state(&ada.test_database).await];
    drop(service);

    let endpoint = format!("https://localhost:{}", provider.port);
    let from_disk = ["1", &password, ""];
    let from_provider = [
        "2",
        &endpoint,
        "us-east-1",
        BUCKET,
        "private-cloud",
        "backup-key",
        SECRET_ACCESS_KEY,
        &password,
        "1",
    ];
    for input in [&from_disk[..], &from_provider] {
        ada.test_database.replace_with_empty_core().await;
        let (is_restored, printed) = restore(&ada.test_database, &additions, input);
        assert!(is_restored, "{printed}");
        assert!(!printed.contains(&password), "{printed}");
        assert_eq!(data(&ada.test_database).await, backed_up);

        let data_state = data_state(&ada.test_database).await;
        assert!(!data_states.contains(&data_state));
        data_states.push(data_state.clone());
        let old_session = crate::http::send_with_token(&ada.core, "GET", "/me", &ada.token).await;
        assert_eq!(old_session, crate::http::error(401, "not_signed_in"));
        let access: i64 = ada
            .test_database
            .fetch_as_admin("SELECT (SELECT count(*) FROM core.sessions) + (SELECT count(*) FROM core.recovery_codes)")
            .await;
        assert_eq!(access, 0);

        let (status, signed_in) = ada.sign_in(Value::Null).await;
        assert_eq!(status, axum::http::StatusCode::OK, "{signed_in}");
        let new_token = token(&signed_in);
        let (_, changes) =
            crate::http::send_with_token(&ada.core, "GET", "/sync/changes?since=0", &new_token)
                .await;
        assert_eq!(changes["data_state"], data_state.as_str());
        assert_eq!(
            changes["items"][0]["conflicts"].as_array().unwrap().len(),
            1
        );
        // The Backup goes on as before.
        let (_, backup) =
            crate::http::send_with_token(&ada.core, "GET", "/backup", &new_token).await;
        assert_eq!(backup["settings"], crate::backup::settings(on.clone()));
        assert_eq!(backup["password"], "in_use");
        assert_eq!(backup["is_running"], false);
    }
}

#[tokio::test]
#[ignore = "needs the image of the Backup: deploy/backup-test.sh"]
async fn restore_replaces_users_only_after_a_confirmation() {
    let ada = SignedInAda::new(Value::Null).await;
    ada.add_conflict().await;
    let password = ada.set_backup_password().await;
    let disk = Disk::new();
    let service = start_service(&ada.test_database, &disk.mount());
    ada.wait_for_disk().await;
    let earlier = ada.backup().await;
    let on = json!({"enabled": true, "disk_enabled": true});
    assert_eq!(ada.change_settings(on).await, done());
    assert_success(&ada.finished_run(&earlier).await["disk"]);
    disk.make_older(&password);
    let older = data(&ada.test_database).await;
    ada.add_conflict().await;
    let newer = data(&ada.test_database).await;
    assert_success(&ada.back_up_now().await["disk"]);
    assert_eq!(disk.snapshot_count(&password), 2);

    let mount = disk.mount();
    let restore = |input: &[&str]| restore(&ada.test_database, &mount, input);
    assert_refused(restore(&["1", &password, "2", "yes"]), "users_exist");
    assert_refused(restore(&["1", &password, "2"]), "restore_input");
    assert_refused(restore(&["1", &password, "3", "REPLACE"]), "restore_input");
    assert_refused(restore(&["1", "wrong", "1", "REPLACE"]), "wrong_password");
    let no_disk: [String; 0] = [];
    assert_refused(
        self::restore(
            &ada.test_database,
            &no_disk,
            &["1", &password, "", "REPLACE"],
        ),
        "disk_missing",
    );
    assert_eq!(data(&ada.test_database).await, newer);
    ada.backup().await; // the Session still exists

    // The service and the Core stay connected during the restore. An attempt that broke off left the database closed.
    ada.test_database.close().await;
    let (is_restored, printed) = restore(&["1", &password, "2", "REPLACE"]);
    assert!(is_restored, "{printed}");
    assert!(printed.contains("2026-01-15 01:00 UTC"), "{printed}");
    assert_eq!(data(&ada.test_database).await, older);
    assert_eq!(ada.test_database.database_names().await.len(), 1);
    let new_token = token(&ada.sign_in(Value::Null).await.1);
    retry(
        "the service goes on with the restored database",
        async || {
            let (_, backup) =
                crate::http::send_with_token(&ada.core, "GET", "/backup", &new_token).await;
            (backup["disk_configured"] == true && backup["is_running"] == false).then_some(())
        },
    )
    .await;
    // A run with the restored state keeps the newer Backup.
    ada.test_database
        .execute_as_admin("UPDATE core.backup_state SET run_requested_at = now()")
        .await;
    retry("the next Backup is there", async || {
        (disk.snapshot_count(&password) == 3).then_some(())
    })
    .await;
    drop(service);
}

#[tokio::test]
#[ignore = "needs the image of the Backup: deploy/backup-test.sh"]
async fn damaged_backup_fails_the_trial_and_restores_nothing() {
    let ada = SignedInAda::new(Value::Null).await;
    ada.add_conflict().await;
    let password = ada.set_backup_password().await;
    let disk = Disk::new();
    let _service = start_service(&ada.test_database, &disk.mount());
    ada.wait_for_disk().await;
    let earlier = ada.backup().await;
    assert_eq!(
        ada.change_settings(json!({"enabled": true, "disk_enabled": true}))
            .await,
        done()
    );
    let backup = ada.finished_run(&earlier).await;
    assert_eq!(backup["disk"]["trial_error"], Value::Null);
    let last_trial = backup["disk"]["last_trial_at"].clone();
    // Not every run is followed by a trial.
    assert_eq!(ada.back_up_now().await["disk"]["last_trial_at"], last_trial);

    // The same size, but other bytes, as a failing disk leaves them
    disk.container.sh(&format!(
        "for file in $(find {FOLDER}/data -type f); do
           chmod 600 $file; dd if=/dev/urandom of=$file bs=1 seek=100 count=64 conv=notrunc 2>/dev/null
         done"
    ));
    ada.test_database
        .execute_as_admin(
            "UPDATE core.backup_targets SET last_trial_at = last_trial_at - interval '7 days'",
        )
        .await;
    let backup = ada.back_up_now().await;
    assert_eq!(backup["disk"]["trial_error"], "not_restorable");
    assert_ne!(
        backup["disk"]["last_trial_success_at"],
        backup["disk"]["last_trial_at"]
    );

    // The newest Backup has only new content. The older one is damaged.
    let before = data(&ada.test_database).await;
    let refused = restore(
        &ada.test_database,
        &disk.mount(),
        &["1", &password, "2", "REPLACE"],
    );
    assert_refused(refused, "not_restorable");
    assert_eq!(data(&ada.test_database).await, before);
    assert_eq!(ada.test_database.database_names().await.len(), 1);
}

/// The schema before the migrations 3 and 4 stands for an older version, and an unknown migration for a newer one.
#[tokio::test]
#[ignore = "needs the image of the Backup: deploy/backup-test.sh"]
async fn older_schema_is_migrated_and_a_newer_one_refused() {
    let old = SignedInAda::new(Value::Null).await;
    old.add_conflict().await;
    let expected = data(&old.test_database).await;
    old.test_database
        .execute_as_admin(
            "CREATE FUNCTION core.is_session_expired(last_used_at timestamptz) RETURNS boolean LANGUAGE sql STABLE
               AS $$ SELECT false $$;
             ALTER POLICY sessions_own ON core.sessions
               USING (user_id = core.current_user_id() AND NOT core.is_session_expired(last_used_at));
             DROP FUNCTION core.is_session_expired(timestamptz, boolean);
             ALTER TABLE core.sessions DROP COLUMN is_persistent;
             DROP TABLE core.backup_settings, core.backup_secrets, core.backup_state, core.backup_targets, core.data_state;
             DROP FUNCTION core.confirm_backup_password, core.last_planned_backup, core.is_admin;
             DELETE FROM _sqlx_migrations WHERE version >= 3;",
        )
        .await;
    let mut row_counts: Value = old
        .test_database
        .fetch_as_admin(
            "SELECT jsonb_object_agg(format('%I.%I', schemaname, tablename),
                      (xpath('/row/count/text()', query_to_xml(format('SELECT count(*) FROM %I.%I', schemaname, tablename),
                                                               false, true, '')))[1]::text::bigint)
               FROM pg_tables WHERE schemaname IN ('core', 'public')",
        )
        .await;
    let disk = Disk::new();
    disk.restic("password", "init");
    let back_up = |row_counts: &Value| {
        disk.container.sh(
            "rm -rf /var/lib/private-cloud-backup/dump && mkdir /var/lib/private-cloud-backup/dump",
        );
        let dump = docker(&[
            "run",
            "--rm",
            "--network",
            "host",
            "--volumes-from",
            &disk.container.0,
            "--entrypoint",
            "pg_dump",
            &image(),
            "--format=custom",
            "--file=/var/lib/private-cloud-backup/dump/core.dump",
            &old.test_database.admin_url(),
        ]);
        assert!(dump.status.success());
        disk.container.sh(&format!(
            "echo '{row_counts}' > /var/lib/private-cloud-backup/dump/row-counts.json"
        ));
        disk.restic(
            "password",
            "backup --host private-cloud /var/lib/private-cloud-backup/dump",
        );
    };
    back_up(&row_counts);
    let empty = TestDatabase::migrated().await;
    let (is_restored, printed) = restore(&empty, &disk.mount(), &["1", "password", ""]);
    assert!(is_restored, "{printed}");
    assert_eq!(data(&empty).await, expected);
    data_state(&empty).await;

    // A Backup in which a row is missing
    row_counts["core.items"] = json!(2);
    back_up(&row_counts);
    let empty = TestDatabase::migrated().await;
    let refused = restore(&empty, &disk.mount(), &["1", "password", ""]);
    assert_refused(refused, "not_restorable");
    row_counts["core.items"] = json!(1);

    old.test_database
        .execute_as_admin("UPDATE _sqlx_migrations SET version = 9999 WHERE version = 2")
        .await;
    back_up(&row_counts);
    let empty = TestDatabase::migrated().await;
    assert_refused(
        restore(&empty, &disk.mount(), &["1", "password", ""]),
        "backup_too_new",
    );
    let users: i64 = empty
        .fetch_as_admin("SELECT count(*) FROM core.users")
        .await;
    assert_eq!(users, 0);
}
