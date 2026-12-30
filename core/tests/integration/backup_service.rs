//! The Backup with its real image: the service, restic and the tools of Postgres. A file system in memory plays the USB
//! disk. `deploy/backup-test.sh` builds the image and runs these tests; `cargo test` alone leaves them out.

use std::process::{Command, Output, Stdio};

use serde_json::{Value, json};

use crate::backup::done;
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
            let is_new = ["disk"]
                .iter()
                .any(|target| backup[target]["last_run_at"] != earlier[target]["last_run_at"]);
            (is_new && backup["is_running"] == false).then_some(backup)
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
