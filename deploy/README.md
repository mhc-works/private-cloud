# Operation of the Core on the Pi

The Core runs as a container beside Postgres and nginx (ADR 0014, 0015, 0017). In front of them is a Nginx Proxy Manager (NPM), which belongs to another stack. NPM holds ports 80 and 443 and ends TLS. No service of this stack publishes a port.

The CI (`.github/workflows/core-image.yml`) publishes the arm64 images `ghcr.io/mhc-works/private-cloud-core` and `ghcr.io/mhc-works/private-cloud-backup`, always both with the same tag. Every state of `main` that changes `core/` or `web/` gets the tag `sha-<short>`, every Git tag `vX.Y.Z` the tag `X.Y.Z`. The image of the Core contains only the Core and the built Web App: no shell, no package manager, no root. So both always have the same version. The image of the [Backup](#backup) is Postgres with restic, curl and the same program, and runs without root too.

`app.example.org` stands for the real domain. The domain and all other private values are only in `deploy/.env`.

## Files

| File | Purpose |
| --- | --- |
| `docker-compose.yml` | The stack. Start order: Postgres, `core_migrate` (migrations), `core_role` (login roles, `db/core-role.sql`), Core and Backup, nginx |
| `.env.example` | Template for `.env`, with a description of every value |
| `deploy.sh` | Installation and every update in one command |
| `home-network.sh` | Prints the home network of the Pi, for `deploy.sh` |
| `nginx/templates/` | Limits and the public site. The nginx image fills in `CORE_DOMAIN` and `CORE_PROXY_ADDRESS` |
| `nginx/snippets/` | What nginx forwards to the Core, and how |
| `nginx/generated/` | `home-network.geo`, written by `deploy.sh`, not in Git |
| `fail2ban/`, `logrotate/` | Ban after failed attempts; rotation of the nginx log |
| `smoke-test.sh` | Starts the whole stack locally and checks it |
| `test-stack.sh` | The stack for `smoke-test.sh` and for the test of the Web App in a browser (`../web/scripts/browser-test.sh`) |
| `backup-test.sh` | Backs up and restores a Core with throw-away data |
| `disk/` | Program and systemd units for the [USB disk](#usb-disk) of the Backup, installed by `deploy.sh` |
| `disk-test.sh` | Tests `disk/` with files that play disks. Only for a throw-away machine, never for the Pi |

## First start

The stack of NPM must run first, because this stack joins its network. If that network is not called `nginx-proxy-manager_default`, set `CORE_PROXY_NETWORK` in `.env`.

### 1. Clone on the Pi

Only `deploy/` belongs on the Pi. The Pi never builds the Core.

```bash
sudo install -d -o "$USER" -g "$USER" /opt/private-cloud
git clone --filter=blob:none --sparse https://github.com/mhc-works/private-cloud.git /opt/private-cloud/repo
cd /opt/private-cloud/repo && git sparse-checkout set deploy
```

The data is in `/opt/private-cloud/data` (`postgres/`, `nginx-log/`), never in the clone. The [Backup](#backup) needs none of these directories: it takes a dump from Postgres.

### 2. Install

```bash
/opt/private-cloud/repo/deploy/deploy.sh
```

Run it as a normal user. The script does everything on the Pi:

1. It updates the clone.
2. It creates `deploy/.env` and generates the passwords. It keeps values that exist; only `CORE_VERSION` changes on every run.
3. It asks for the domain, the fingerprint of the App and, only if it does not find NPM, the address of NPM in the Docker network. Without the fingerprint it starts too, and only the Web App can use passkeys; run it again when you have it.
4. It pulls the newest published images. For about 15 minutes after a merge that is still the one before. If an image is private, it asks for a GitHub login with a token that has `read:packages`.
5. It installs the units for the [USB disk](#usb-disk) of the Backup, shows the connected disks and asks for one; Enter skips that, because the App can choose it later. Then it starts the database, runs the migrations and starts the Core, the Backup and nginx.
6. It checks the status and sets up logrotate and fail2ban.
7. If there is no User yet, it offers a Setup Code. At the first installation answer `n` and do step 3 first. Then do the [Setup](#setup).

The last line is `OK` or `ERROR: ...`. After an error, correct the cause and run it again.

`CORE_PROXY_ADDRESS` must be a fixed address. If it is wrong, nginx sees NPM instead of the clients: all clients share one limit, fail2ban sees only NPM, and Setup and recovery stay closed. The script warns if NPM has another address.

### 3. Public site

Create a proxy host in NPM: your domain, scheme `http`, target `private-cloud-nginx`, port 80, certificate by DNS challenge, "Force SSL" on, no advanced configuration. Then check:

```bash
curl https://app.example.org/status
```

The domain itself opens the Web App: `https://app.example.org` leads to `/app/`. The User signs in there with the same passkey as in the Android App. The Core accepts passkeys from exactly `https://` and the domain, without a subdomain or another port. On the User's own computer, the browser can install the Web App as an App with its own window.

## Update

The same command: `deploy/deploy.sh`. It installs the newest published version with its migrations. Run it also after a change in `.env` or of the network at home.

`deploy/deploy.sh <version>` installs a certain version, such as `sha-0a1b2c3`. An older version works only if no migration came after it.

`CHECK_ONLY=1 deploy/deploy.sh` checks only `.env` and changes nothing.

## Configuration of the Core

`docker-compose.yml` sets these variables from `.env`:

| Variable | Container | Meaning |
| --- | --- | --- |
| `CORE_DATABASE_URL` | `core` | Postgres URL of the login role `core`. The role is no superuser and has no rights on tables; it may only switch to `core_user` |
| `CORE_RELYING_PARTY_ID` | `core` | Domain to which the passkeys are bound, from `CORE_DOMAIN`. The Web App under `https://` and this domain may use them |
| `CORE_ANDROID_CERTIFICATE_FINGERPRINTS` | `core` | SHA-256 fingerprints of the certificates that sign the Android App, separated by commas. `/.well-known/assetlinks.json` shows them, and the Core accepts passkeys only from these apps and from the Web App. Empty: only from the Web App |
| `CORE_MIGRATION_DATABASE_URL` | `core_migrate`, `core_restore` | Postgres URL of the role that owns the tables, for `migrate`, `setup-code`, `recovery-code` and `restore`. The running Core must not have it, so that it cannot issue codes: `serve` refuses to start if the variable is set |
| `CORE_BACKUP_DATABASE_URL` | `core_backup` | Postgres URL of the login role `core_backup`. The role reads everything and writes only the state of the Backup |
| `CORE_BACKUP_FOLDER` | `core_backup`, `core_restore` | Where the Pi mounts the folder on the [USB disk](#usb-disk), fixed in `docker-compose.yml`. Empty: no disk |
| `CORE_BACKUP_MOUNTS` | `core_backup`, `core_restore` | The directory above it, fixed too |
| `CORE_WEB_APP_FOLDER` | set by the image | Folder of the built Web App. `serve` reads it at the start and refuses one without a start page. Without the variable there is only the API |
| `CORE_LISTEN_ADDRESS` | not set | Address of the API in the container, default `0.0.0.0:8080` |

Memory limits: Postgres 512 MB, Core 256 MB, Backup 512 MB, nginx 64 MB. `sudo docker stats` shows the use.

The commands of the Core are `serve`, `migrate`, `setup-code`, `recovery-code <name>`, `healthcheck`, `backup` and `restore`. The last two need the image of the Backup. The health check of the image calls `healthcheck`, which asks for `GET /status`. The status is 200 without a database too; the body then says `degraded`.

A Session of the Android App expires after 90 days without use, one of the Web App after 24 hours without use, or after 90 days if the User chose "Remember me". `serve` deletes expired Sessions at the start and every hour.

## Setup

The Setup creates the first User, who becomes Admin. There are two ways, with the same result:

- **In a browser:** Do [the DNS at home](#let-the-domain-lead-directly-to-the-pi-at-home), then [set up the first User](#set-up-the-first-user). No Android device is needed.
- **In the Android App:** First also [prepare the App](#prepare-the-android-app-once). You can do that later too; the passkey from the browser then works in the App, if your password manager brings it to the phone.

Two locks protect it:

- **Only from the home network.** nginx answers 404 to `/setup/` and `/recovery/` for every other address. `deploy.sh` detects the network of the Pi on every run and prints it. Other private networks and Docker networks do not count. If the detection does not fit, for example for a VPN, set `CORE_HOME_NETWORK` in `.env`.
- **Only with the Setup Code from the Pi.** The code is valid for 15 minutes and one use. A new code replaces the old one. The database stores only its hash, no endpoint returns it, and it is not in the log of the Core. After the Setup there is no code any more.

### Let the domain lead directly to the Pi at home

At home the domain must resolve to the IPv4 address of the Pi in the home network, and to no IPv6 address. Otherwise Setup and recovery answer 404 even in the Wi-Fi at home:

- **IPv6:** The Docker network of NPM has no IPv6. NPM then sees the address of the Docker gateway instead of the client.
- **Public IPv4:** The router can replace the address of the client with its own public address.

With Pi-hole as the DNS server at home, add two lines to the setting `misc.dnsmasq_lines`. Keep the lines that are already there. `192.168.1.10` stands for the address of the Pi:

```
address=/app.example.org/192.168.1.10
local=/app.example.org/
```

The second line stops Pi-hole from asking the internet for the IPv6 address. Delete an IPv6 entry for the domain under "Local DNS Records", if there is one. Check with the address of Pi-hole; the second command must print nothing:

```bash
dig +short A app.example.org @192.168.1.10
dig +short AAAA app.example.org @192.168.1.10
```

A phone away from home can do the Setup through a VPN into the home network. The VPN must use Pi-hole as its DNS server and give the phone an address of the home network. For another range set `CORE_HOME_NETWORK`. "Private DNS" of Android must not name a provider, because that bypasses Pi-hole. The same goes for "secure DNS" (DNS over HTTPS) in a browser: turn it off if the Web App says that this works only in the home network.

### Prepare the Android App once

Android offers passkeys only to an app that the domain names with its signature. The debug package of the CI has a different signature in every run and does not work. The App needs a release keystore:

1. Create the keystore on your own computer, outside the repository. Keep the password and a backup of the keystore in the password manager. If it is lost, every device needs a newly signed App and the Core a new fingerprint.

   ```bash
   keytool -genkeypair -v -keystore ~/privatecloud-release.jks -alias privatecloud \
     -keyalg RSA -keysize 4096 -validity 10000 -dname "CN=Private Cloud"
   ```

2. Create the GitHub environment `release`, which admits only the branch `main`. Do this before the first merge: a workflow that finds no such environment creates it without protection. If the second command answers that the rule already exists, continue.

   ```bash
   gh api -X PUT repos/mhc-works/private-cloud/environments/release \
     -F 'deployment_branch_policy[protected_branches]=false' -F 'deployment_branch_policy[custom_branch_policies]=true'
   gh api -X POST repos/mhc-works/private-cloud/environments/release/deployment-branch-policies -f name=main -f type=branch
   ```

   This must show `branch main` and nothing else:

   ```bash
   gh api repos/mhc-works/private-cloud/environments/release/deployment-branch-policies \
     --jq '.branch_policies[] | "\(.type) \(.name)"'
   ```

3. Store the keystore as secrets of this environment, never as secrets of the repository: any workflow on any branch can read those. `gh` asks for the password without showing it. The names are those in `.github/workflows/android.yml` and `release.yml`:

   ```bash
   base64 -w0 ~/privatecloud-release.jks | gh secret set ANDROID_KEYSTORE_BASE64 -R mhc-works/private-cloud --env release
   gh secret set ANDROID_KEYSTORE_PASSWORD -R mhc-works/private-cloud --env release
   ```

   If the repository itself still holds secrets with these names or `PLAY_SERVICE_ACCOUNT_JSON`, delete them with `gh secret delete <name> -R mhc-works/private-cloud`, once a run has signed the App. If you use Google Play, wait for the first release that succeeds. Before you delete them, `gh secret list -R mhc-works/private-cloud --env release` must show all the names. GitHub takes a secret of the repository if the environment lacks it, so only the next run proves that the values in the environment are right.

   After that, the workflow `Android` builds the signed package `privatecloud-release-apk` on every push to `main` that changes the App. A pull request is never signed. The package does not contain the address of your Core: the App asks for it at the first start.

4. Print the fingerprint. It is public. For a new keystore, enter it as `upload_key_sha256` in `.github/workflows/release.yml`. Then run `deploy/deploy.sh` on the Pi, which asks for it:

   ```bash
   keytool -list -v -keystore ~/privatecloud-release.jks -alias privatecloud | grep SHA256
   ```

5. Check from anywhere. Expected: status 200, `content-type: application/json`, no redirect, `com.mhc_works.privatecloud` and the fingerprint. Google keeps the file for a while, so a correction can take time to reach the device.

   ```bash
   curl -i https://app.example.org/.well-known/assetlinks.json
   ```

### Install through Google Play (instead of `adb`)

The internal test of Google Play installs the App for up to 100 Google accounts that you name. Nobody else finds it. You need a developer account in the Play Console of Google.

A merged pull request with the label `release` that changes something under `android/` or `vertrag/`, other than Markdown, starts the workflow `Release`. It calls the [shared release workflow](https://github.com/mhc-works/android-release) of the apps of mhc-works, which checks the App, sets the version from the date, signs the bundle and publishes it to the testers. Set the label before the merge; in a new repository create it first with `gh label create release`. If a release fails, its [README](https://github.com/mhc-works/android-release#when-a-release-fails) names the next step.

Google accepts an upload by the workflow only after a first upload by hand. Until then do not store the service account:

1. Merge a pull request with the label `release`. Without the service account the workflow keeps the signed bundle in its run. Take the ID of that run from the list, and only if the run succeeded:

   ```bash
   gh run list -R mhc-works/private-cloud -w release.yml -b main -e push -s success
   gh run download <run ID> -R mhc-works/private-cloud -n signed-release-bundle
   ```

2. Create the app in the Play Console. The store listing needs the language of `release_notes_language` in `.github/workflows/release.yml`: Google Play takes release notes only for a language of the listing. Under "Internal testing", add the Google accounts of the testers and create a release with `app-release.aab`. Let Google generate the app signing key. Your keystore stays the upload key. Roll out the release; before that no tester can install the App.
3. Google signs the installed App with its own key. Copy every SHA-256 fingerprint of an app signing key from the page "Play app signing". There can be several.
4. Add them on the Pi to `CORE_ANDROID_CERTIFICATE_FINGERPRINTS` in `deploy/.env`, separated by commas. Keep the fingerprint of your keystore if you also install with `adb`. Then run `deploy/deploy.sh`.
5. Open the opt-in link of the test on the device and install the App.

6. Let the workflow publish every later version. In the Google Cloud Console enable the "Google Play Android Developer API" and create a service account with a JSON key, or use an existing one. In the Play Console, under "Users and permissions", give it the right to release this app to testing tracks. Save the key outside the clone, store it as a secret of the environment `release` and delete the file:

   ```bash
   gh secret set PLAY_SERVICE_ACCOUNT_JSON -R mhc-works/private-cloud --env release \
     < ~/play-service-account.json && rm ~/play-service-account.json
   ```

An App from `adb` and an App from Google Play have different signatures. Uninstall one before you install the other.

### Set up the first User

**In a browser**

1. Connect the computer to the network at home, where the domain must [lead directly to the Pi](#let-the-domain-lead-directly-to-the-pi-at-home), and open `https://app.example.org`. It shows the Setup as long as there is no User.
2. Get the code on the Pi. `deploy/deploy.sh` offers it at the end, or:

   ```bash
   cd /opt/private-cloud/repo/deploy && sudo docker compose run --rm core_migrate setup-code
   ```

3. Enter a username and the code, and create the passkey. Save it in a password manager that your phone uses too, or choose the phone in the dialog of the browser. A passkey that is only on the computer does not work in the App and is lost with the computer.
4. Check: `curl https://app.example.org/status` contains `"setup":"completed"`.

**In the Android App**

1. If you installed the App through Google Play, go to step 2. Otherwise download the signed package from a push to `main`. Never download it without the run: anybody can upload an artifact of the same name with a pull request.

   ```bash
   run_id=$(gh run list -R mhc-works/private-cloud -w android.yml -b main -e push -s success -L 1 --json databaseId --jq '.[0].databaseId') \
     && gh run download "$run_id" -R mhc-works/private-cloud -n privatecloud-release-apk \
     && "$(ls -d "$ANDROID_HOME"/build-tools/* | sort -V | tail -1)/apksigner" verify --print-certs app-release.apk
   ```

   The SHA-256 digest must be the fingerprint of your keystore. Then remove a debug version and run `adb install -r app-release.apk`.
2. Connect the phone to the Wi-Fi at home, where the domain must [lead directly to the Pi](#let-the-domain-lead-directly-to-the-pi-at-home). The phone needs a screen lock and a password manager for passkeys.
3. Get the code on the Pi as in the browser, enter a username and the code in the App, and confirm the passkey.
4. Check the status as in the browser.

| Problem | Cause |
| --- | --- |
| 404 with an error page of nginx, or the Superapp says that this works only in the home network, although the device is there | nginx sees an address outside the home network. The address is in `/opt/private-cloud/data/nginx-log/access.log`. If it is the address of a Docker gateway or the public address of your router, see [the DNS at home](#let-the-domain-lead-directly-to-the-pi-at-home). Run `deploy/deploy.sh` again (new IPv6 prefix), or set `CORE_HOME_NETWORK`. If it is the address of NPM, correct `CORE_PROXY_ADDRESS` |
| `invalid_code` | Mistyped, older than 15 minutes, used, or replaced by a newer code |
| `unavailable` | Postgres does not answer |
| `passkey_rejected`, or the device does not create the passkey, in the App | The signature of the App is not in `CORE_ANDROID_CERTIFICATE_FINGERPRINTS`, or Google still has the old asset links |
| `setup_completed` | A User exists. If the answer of the Core was lost, sign in with the new passkey |

## Recovery of a lost passkey

The Admin issues a Recovery Code for one User on the Pi. The name is the one on the account page; upper and lower case matter:

```bash
cd /opt/private-cloud/repo/deploy && sudo docker compose run --rm core_migrate recovery-code "<name>"
```

The code is valid for 15 minutes and one use. A new code for the same User replaces the old one. The User enters it in the home network and creates a new passkey, in one of two ways:

- **In a browser:** Open `https://app.example.org` and choose "Lost your passkey?". This works on any computer, without an Android device. For the passkey the same rule holds as [at the Setup](#set-up-the-first-user): save it in the password manager or on a phone.
- **In the Android App:** Choose "Lost your passkey?" on the first page.

Outside the home network both say so; the [problems at the Setup](#set-up-the-first-user) have the same causes here.

**The new passkey ends all previous passkeys and Sessions of this User on all devices.** Issuing the code alone ends nothing.

A begun Setup or recovery lives only in the memory of the Core, for five minutes. After a restart of the Core, enter the code again.

## Backup

The service `core_backup` backs up the whole database, encrypted with restic (ADR 0018). The Admin turns it on in the Superapp and sets the time, how long Backups are kept, and the targets there. The defaults: every night at 1 o'clock in the time zone of the device that turns it on, kept for 7 days, 4 weeks and 6 months. All Backups of the last 7 days stay, whatever the settings say. The service makes up for a missed run as soon as it runs again. Once a week it restores the newest Backup from the disk for a trial, once a month the one from the provider.

**Keep the password of the Backup and the access to the provider in the password manager.** The Superapp shows the password only once. Without it nobody can read the Backups, and there is no way to reset it.

The page "Backup" in the Android App turns it on: Today › Account › Backup, only for the Admin. It creates the password, takes the targets and shows the state of each one. It opens only with biometrics or the screen lock of the device, so the device needs a screen lock. The targets need some preparation:

### USB disk

Connect the disk and choose it on the page "Backup" in the Android App. The page lists the USB disks with name, size and file system, whether they are mounted or not. "Reload list" shows a disk that was just connected. `deploy/deploy.sh` shows the same list and asks for a disk as long as none is ready, for example on a new Pi without the App. The files on the disk stay as they are: the Backup uses only its own folder `private-cloud` there. Another service may use the same disk and mount and unmount it at any time.

- **The disk needs ext4.** Others appear with the reason. The disk that the Pi runs from and disks that are encrypted, unformatted or part of a RAID or LVM do not appear. Nothing here formats a disk.
- **The Pi mounts the folder on demand** at `/mnt/private_cloud/backup` and unmounts it after 10 minutes without use, also after a restart and when the disk comes back under another device name. A monitoring service that asks for the free space does not keep it mounted. `/etc/fstab` stays as it is. Never put anything else into `/mnt/private_cloud`: the container of the Backup sees all of it.
- **Another disk:** Choose it in the App ("Use another disk"). If a Backup runs, the change waits for its end. The old Backups stay on the old disk. If the Pi cannot use the new disk, it uses none until you choose again, also the old one.

- **A setup by hand** with a line in `/etc/fstab`, as this guide described it before, no longer has an effect. `deploy.sh` changes nothing there and names the lines to remove. The folder has the same name, so after the choice the Backups go on in it.

If the disk is missing, the run fails with `disk_missing`, and the page says so. Once it is connected again, the Backup goes on without a new choice. The service never creates the folder, so it never writes to the system disk instead. If somebody pulls the disk out during a Backup, the Pi can use it again only after 10 minutes without a Backup.

**What services on the same disk share:** The kernel keeps one state per disk. While the folder is mounted, another service can mount the disk only for reading and writing, not with `ro`; if the other service has it mounted with `ro`, the Backup fails. The options `errors=`, `commit=` and `data=` come from whoever mounts the disk first. The Backup sets none of them.

**Connect only disks that you trust.** A disk with the setting `errors=panic` stops the Pi when its file system is damaged. `sudo tune2fs -l <device>` shows it as "Errors behavior".

| Problem | Next step |
| --- | --- |
| The disk is not in the list | `lsblk -o NAME,SIZE,FSTYPE,TRAN`: it needs `usb` and a partition with a file system |
| "its ID is missing or another disk has the same" | One disk is a copy of the other. Disconnect one of them. Until then no Backup goes to either |
| "the Backup cannot use this disk", or in the App "The Pi cannot use the chosen disk" | `sudo journalctl -u 'private-cloud-disk*' -u 'mnt-private_cloud*'`. Either a Backup still uses the former disk, or `private-cloud` on the disk is a link, a file or a folder that does not belong to the user 70 |
| The App says that the Pi does not answer with its USB disks | Run `deploy/deploy.sh` and read its warnings. Then `systemctl status private-cloud-disk.path private-cloud-disk-check.path` and `sudo journalctl -u private-cloud-disk`. "trigger-limit-hit": too many requests in a minute stopped the unit. `deploy.sh` starts it again, or `sudo systemctl restart private-cloud-disk.path private-cloud-disk-check.path` |
| "util-linux ... is older than 2.39" | Update to Raspberry Pi OS 13 (trixie) or newer |

The service checks before each run that 10 % of the disk stay free. It counts the full size of the dump; if that would not fit above the limit, the run fails with `disk_full` and writes no Backup to the disk. Another service can still fill the disk during the run. The provider still gets its Backup.

### S3 provider

Any provider with an S3 interface and https works. It gets only encrypted data. Two rules protect the Backups if somebody takes over the Pi:

- **The bucket keeps versions** and deletes them only 30 days after somebody hid or replaced them.
- **The key may write and delete files, but not delete a version for good**, and it may not change the rules of the bucket.

The rights of the key by their S3 names: `s3:ListBucket` and `s3:GetBucketLocation` for the bucket, `s3:GetObject`, `s3:PutObject` and `s3:DeleteObject` for the files in the folder. Never `s3:DeleteObjectVersion` or `s3:PutLifecycleConfiguration`.

At Backblaze B2:

1. Create a private bucket. Under "Lifecycle Settings" choose "Keep prior versions for this number of days" and enter 30.
2. Create the key with `b2`, the command-line tool of Backblaze. The web page adds the right `deleteFiles` to every key that may write, and that right deletes versions for good.

   ```bash
   b2 key create --bucket <bucket> --name-prefix "private-cloud/" private-cloud-backup \
     listAllBucketNames,listBuckets,listFiles,readFiles,writeFiles
   ```

   The output is the key ID and the secret key. Store both in the password manager at once.
3. In the Superapp enter the address (`https://s3.<region>.backblazeb2.com`), the region, the bucket, the folder `private-cloud` and the key.

"Check connection" writes, reads and deletes a small file. It warns if the bucket keeps no versions or if the key can delete them for good. It cannot see whether the rule for 30 days is set. At a provider that is not Backblaze, the rule is a lifecycle rule for noncurrent versions with 30 days.

### Messages and Healthchecks

The Android App of the Admin looks at the Backup every 6 hours, also in the background and after a restart of the device. It shows a message if a Backup or a trial restore failed, or if the newest Backup is older than two intervals and at least two days. If it cannot reach the Core, it decides from what it saw last, so a Pi that is off is noticed too. Android must allow the messages: the App asks when you turn the Backup on, and the page "Backup" says if they are not allowed. After an update of the App, open it once.

Healthchecks, hosted or your own, is a second way that does not depend on the phone. It is off until you enter an address on the page "Backup": the address of a check, such as `https://hc.example.org/ping/<uuid>`. The Pi then calls `<address>/start` before each run, and `<address>` after a success or `<address>/fail` after a failure. It sends no text. A run counts as failed if a target that is on failed, or a trial restore of this run. Set the period of the check to the interval of the Backup. The Core can set or remove the address but never read it. If Healthchecks does not answer, the Backup goes on as usual.

### Restore

The command needs the clone of this repository, the access to the Backup and its password. Everything it asks for goes through the keyboard. Never put a password into the command.

**On a new or empty Pi:**

1. Do [the first start](#first-start) up to `deploy.sh`. **Use the same domain as before**: the passkeys are bound to it. Answer `n` to the question about a Setup Code. For a Backup on the USB disk, connect it before that and [choose it](#usb-disk) in the list.
2. Restore:

   ```bash
   cd /opt/private-cloud/repo/deploy && sudo docker compose run --rm core_restore
   ```

   The command asks for the disk or the provider, the access and the password. It shows all Backups; Enter takes the newest.
3. Run `deploy/deploy.sh` again. Its last line is `OK`.
4. Set up the [public site](#3-public-site) if the proxy host is gone, and let the domain lead to the new Pi.
5. Sign in with the passkey. All Sessions are gone, so every User signs in again on every device. The devices then send what the Core lacks.

**On a Pi that still has Users** the command stops until you type `REPLACE`. After that, everything newer than the Backup is lost on the Pi. The rest is the same as step 2. The Core and the Backup keep running.

Two things to know afterwards:

- Passkeys that were deleted since the Backup are valid again. If somebody lost a device since then, issue a [Recovery Code](#recovery-of-a-lost-passkey) at once.
- The Backup goes on with the settings and the password of the restored state.

After an error the database is as it was. A Backup of a newer version of the Core is refused: install that version first.

If the Private Cloud itself is not available, restic alone reads a Backup. The files in it are a dump for `pg_restore` and the number of rows of each table.

## Limits and bans

nginx limits every address to 10 requests per second with a burst of 20. The files of the Web App have a limit of their own, 20 per second with a burst of 50, so opening the page takes nothing from the API. A stricter limit of 1 request per second with a burst of 5 applies to the sign-in, and another one to Setup and recovery together. Requests above a limit get 429.

fail2ban counts the answers 401 and 403 in the nginx log: a request without a valid Session, a rejected sign-in, a wrong code. 10 in 10 minutes ban the address for one hour, for all host names of the Pi. 404 does not count: neither Setup from outside nor an unknown path is a failed attempt.

```bash
sudo fail2ban-client status core-failed-attempts
sudo fail2ban-client set core-failed-attempts unbanip <address>
```

After the first deployment, test a ban once: `banip <address>` instead of `unbanip`, check from that address, then `unbanip`.

## Logs and error kinds

`sudo docker logs private-cloud-core` shows the log of the Core as JSON. It never contains error texts of the database, request paths, names, codes or tokens. `error_kind` names the error. For the services that end after the start, use `sudo docker compose logs core_migrate core_role` in `deploy/`. `sudo docker logs private-cloud-backup` shows the log of the Backup, with the same rules; `backup_target` names the target (`disk` or `s3`).

`sudo docker logs private-cloud-db` shows when the Admin issued a Setup Code or a Recovery Code, never the code or the name. The command itself runs in a container that Docker deletes together with its log.

nginx writes `/opt/private-cloud/data/nginx-log/access.log` without the query, and every address below `/app/` only as `/app/`, because it can name an Item; logrotate rotates it weekly. Errors of requests are in `sudo docker logs private-cloud-nginx`.

| `error_kind` | Meaning | What to do |
| --- | --- | --- |
| `configuration` | A variable is missing, invalid or not allowed for this command; the message names it. `serve` does not allow `CORE_MIGRATION_DATABASE_URL`; the code commands need it and fail in the container `core` | Correct `.env`; special characters in a password make the URL invalid. Issue codes with `core_migrate` |
| `connection` | The database is not reachable. For the running Core only a warning: it keeps running, the status is `degraded`, and it checks the login role as soon as the database answers | Check `sudo docker logs private-cloud-db` |
| `authentication` | The database rejects the credentials | Run `deploy.sh` again; it sets all passwords from `.env` |
| `query` | The database rejects a query | Check that `core_migrate` and `core_role` succeeded; otherwise it is a bug in the Core |
| `migration` | A migration failed | Check that the database belongs to this version. Until the first productive use the schema can change; then start with an empty database |
| `postgres_too_old` | Postgres is older than 16; the Core does not start | Use the image from `docker-compose.yml` |
| `superuser_role` | The login role is a superuser; the Core does not start | Use the role from `db/core-role.sql` |
| `role_cannot_switch` | The login role may not switch to `core_user`; the Core does not start | Run `deploy.sh` again; it runs `db/core-role.sql` |
| `no_android_certificate` | Warning: no fingerprint. Only the Web App can use passkeys, the Android App cannot | Set `CORE_ANDROID_CERTIFICATE_FINGERPRINTS` if you use the Android App |
| `listen` | The API cannot listen on `CORE_LISTEN_ADDRESS` | Check whether another process uses the port |
| `unhealthy` | `healthcheck`: the Core does not answer with 200 | Check `sudo docker logs private-cloud-core` |
| `usage` | Unknown command, or `recovery-code` without exactly one name | Use a command from the message; put a name with spaces in quotation marks |
| `setup_completed` | `setup-code`: a User exists, so there is no Setup Code | Sign in, or issue a Recovery Code |
| `unknown_user` | `recovery-code`: no User has exactly this name | Check the name |
| `dump_failed` | Backup: `pg_dump` failed, or its file is not readable. No target got a Backup | Check the free space of the system disk and `sudo docker logs private-cloud-db` |
| `disk_missing` | Backup: the folder is not on a mounted disk | Connect the disk. If none is chosen yet, choose one in the App, see [USB disk](#usb-disk) |
| `disk_no_answer` | Backup: the disk helper on the Pi did not answer a request of the App | Run `deploy.sh` and read its warnings, see [USB disk](#usb-disk) |
| `disk_not_listed` | Backup: the disk that the Admin chose was disconnected meanwhile | Connect it, reload the list in the App and choose it again |
| `disk_not_usable` | Backup: the Pi cannot mount the chosen disk or prepare the folder on it | See the table in [USB disk](#usb-disk) |
| `disk_full` | Backup: the new Backup would leave less than 10 % of the USB disk free. Nothing new was written; old Backups were still removed as the settings say | Free space on the disk, keep fewer old Backups in the Superapp, or use a larger disk. The next run works without any other step |
| `target_failed` | Backup: the target does not answer, is full or refuses to write. The older Backups stay | Check the free space and the connection; check the provider in the Superapp |
| `provider_not_checked` | Backup: the last check of the provider did not succeed, so nothing went there | The service repeats the check before each run. If it fails again, correct the access in the Superapp |
| `wrong_password` | Backup or `restore`: the target belongs to another password | Restore: check the password. Backup: another Core uses the folder; choose an empty one |
| `cleanup_failed` | Backup: the new Backup is there, but old ones were not removed | Nothing at first: the next run tries again. If it stays, check the rights of the key |
| `not_restorable` | The Trial Restore or `restore` failed: the Backup is damaged or incomplete, or the system disk is full | Restore an older Backup. If the disk is damaged, replace it |
| `interrupted` | Backup or Trial Restore: the last run broke off, for example without power. The service repeats it once | Nothing, if the next run succeeds |
| `provider_unreachable` | Check of the provider: wrong address or region, or no connection | Correct the access |
| `provider_unknown_bucket` | Check of the provider: no such bucket | Correct the name of the bucket |
| `provider_wrong_key` | Check of the provider: it does not know the key, or the secret key is wrong | Enter both parts of the key again |
| `provider_missing_rights` | Check of the provider: the key may not write, read, list or delete in the folder | Give it [the rights](#s3-provider) |
| `healthchecks_unreachable` | Backup: Healthchecks did not take a signal within 10 seconds, or answered without success, such as with a redirect. The Backup itself is not affected | Check the address at Healthchecks and enter it again on the page "Backup" |
| `restore_input` | `restore`: an answer is missing or not one of the choices | Run it again |
| `no_backup` | `restore`: the target holds no Backup | Check the folder or the bucket |
| `users_exist` | `restore`: the Core has Users, and nobody typed `REPLACE` | Run it again if you want to replace them |
| `backup_too_new` | `restore`: the Backup comes from a newer version of the Core | Run `deploy.sh`, then restore again |
| `panic` | Bug in the Core; `source_location` names the place. The request got 500 | Report it |

If the Core cannot delete expired Sessions, it writes a warning with one of the database kinds and tries again after an hour. An expired Session is not valid in the meantime either.

## Smoke test

```bash
deploy/smoke-test.sh                                            # builds the images
deploy/smoke-test.sh <core image:tag> <backup image:same tag>   # tests existing images
```

It starts `docker-compose.yml` as a separate Compose project without published ports and removes everything at the end. A container plays NPM. The test covers the status, the health check, the restrictions of the containers of the Core and the Backup, the limits, the address of the client, the asset links, the delivery of the Web App with its headers, Setup and recovery only from the home network with many spellings of the path, codes only from `core_migrate`, and the filter with a real fail2ban. With a stand-in for Docker it also checks how `deploy.sh` writes `.env` and chooses the version. The last line is `OK` or `ERROR: ...`.

`deploy/backup-test.sh [backup image:tag]` tests the Backup itself with throw-away data and an S3 server in a container: backup, both targets alone and together, missing disk, broken connection, wrong password, damaged Backup, Trial Restore and restore. It needs Cargo.

`deploy/disk-test.sh <core image:tag> <backup image:tag>` tests the [USB disk](#usb-disk) with the real systemd: which requests the disk helper refuses, that neither it nor the container of the Backup reaches the disk or the files of others, Backup, Trial Restore and restore while a second service mounts and unmounts the same disk, a missing disk, another device name, a disk whose folder `private-cloud` belongs to somebody else, and the way from the wish of the Admin in the database to the mounted folder, also for a change of the disk. It also plays a container of the Backup and a disk helper that somebody took over, with wrong requests and planted links. Every disk is a file that the test creates itself; before it formats, mounts or detaches one, it checks that and stops otherwise. It installs units, so it refuses to run outside the CI (`CI=true`), on a Raspberry Pi and beside an installed Private Cloud.

The CI runs all three tests.
