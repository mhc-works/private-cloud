## Android App

The Android App of the Superapp (Kotlin, Compose, ADR 0006), application ID `com.mhc_works.privatecloud`, for Android 16 and newer (`minSdk` 36). Without a Session the App shows the state of the Core and offers the Setup (no User yet) or the sign-in with a passkey, and the recovery with a Recovery Code. With a Session it shows the areas "Today" and "Checklists"; a small icon in the heading of "Today" opens the account page with the User, the devices and the sign-out, for the Admin also the page "Backup". Checklists work without a network and go to the Core with the Sync. It starts by itself after a change, when the App opens and when a network is back; for the closed App a job sends what still waits (`AutomaticSync.kt`).

- `api/`: the API client, generated from `../vertrag/openapi.yaml` by the OpenAPI Generator (version in `gradle/libs.versions.toml`). Never edit `api/src/generated`. After a change to the contract run `scripts/gen.sh`.
- `logic/`: everything without Android, plain JVM and therefore testable without the SDK. `CoreConnection` is the only place that knows the exceptions of the generated client, `PasskeyAccess` does Setup, sign-in and recovery, `PasskeyCeremony` checks for every ceremony that the options belong to the domain of the Core, `Account` does everything with the Session, `HomeFlow` the flow of the home screen, `BackupControl` the page "Backup" of the Admin (`BackupInput` its limits, the same as in the Core). `ItemDatabase` (Room) holds the Items and the queue of unsent Revisions, `LocalItems` is the only class that changes it, `Sync` exchanges it with the Core, `Checklists` knows the content of the Module and the decisions on its Conflicts (`ChecklistConflict`), `Navigation` the pages of the areas. `DesignTokens` is generated from `../vertrag/design-tokens.json` with `scripts/tokens.sh`.
- `app/`: the user interface, all texts, and the ports to the device (`DevicePasskeys`, `DeviceSessionStore`, `DeviceAddressStore`). Keep it thin: logic belongs in `logic/` and is tested there.

### Setup

- JDK 17; the wrapper brings Gradle. The package needs the Android SDK (platform 36): set `ANDROID_HOME`, or `sdk.dir` in `local.properties`.
- **Default address of the Core:** the Gradle property `coreDefaultAddress`, a host such as `core.example.org`. It is private, so never commit it. Locally put `coreDefaultAddress=...` into `~/.gradle/gradle.properties`. The CI never sets it, because everybody can download its packages. Without a value the build works, and the App asks for the address at the first start.
- Debug package: `./gradlew :app:assembleDebug` (in `app/build/outputs/apk/debug/`).
- Passkeys: Android gives them only to an App whose signature the domain of the Core names (`/.well-known/assetlinks.json`, from `CORE_ANDROID_CERTIFICATE_FINGERPRINTS`). A debug package gets none. The CI signs the release package only for a push to `main`. For a local one set `ANDROID_KEYSTORE_FILE` and `ANDROID_KEYSTORE_PASSWORD`, then `./gradlew :app:assembleRelease`. Keystore, GitHub secrets and the check on a device: `../deploy/README.md`.
- Deliberately without `credentials-play-services-auth`: the Credential Manager is part of Android since version 14.

### Check

`scripts/check.sh` before every push; its last line is `OK` or `ERROR: ...`. CI and the pre-push hook run the same script. Without the SDK it skips the package and the check of the translations, and says so.

`scripts/two-devices-test.sh` runs two devices against the real Core and interrupts them at every request (`TwoDevicesTest`). It also sets the database of the Core back, as after a restore. It needs Docker and Rust. The workflow `two-devices.yml` runs it after changes to the Core, the contract or the App; run it yourself after a change to the Sync or the database.

### Rules

- **Texts:** No fixed texts in code. `logic/` returns typed results (`Failure`, `CoreState`, ...) with values such as the address or the HTTP status; only `app/` chooses the text, in `Texts.kt` and the screens. Each `when` over results or error codes is exhaustive without `else`.
- **Languages:** English (`res/values/strings.xml`, the default) and German (`res/values-de/strings.xml`) always change together. A missing or extra translation breaks the build. Only names and commands are `translatable="false"`. Format dates with `textLocale()`.
- **Error codes:** After a new code in the contract the App does not compile until `Texts.kt` has a text for it. A code that the App does not know becomes `Failure.UnknownErrorCode`.
- **Format:** ktlint with the rules in `.editorconfig`, part of `scripts/check.sh`. `./gradlew ktlint -Pformat` corrects the code.
- **Colors and fonts** come only from `DesignTokens`, never as values in the Compose code.
- **Local database:** It holds changes that the Core does not have yet. Never use a destructive migration: a new schema gets a new version, a migration and its exported schema in `logic/schemas/`. Every step of `LocalItems` is one transaction. A Revision that was sent once (`isSending`) keeps its ID and content until the Core has answered, because the Core ignores an ID that it knows. Room and SQLite are other builds on the JVM than on Android: after a change of their version try the App on a device.
- **Tests:** Check behaviour at the interface of `logic/` against a real HTTP server (MockWebServer), with passkeys and stores in memory (`TestCore.kt`). Never replace the client with a mock. Credential Manager and keystore have no automatic test; a person checks them on a device.
- **Security:** Only https to the Core. The token is stored only encrypted with a key from the Android keystore; backup and the transfer to a new device are off. The Items are shown and synced only with the Session of their User (`LocalItems.areOpenIn`), and the sign-out deletes them. The token never goes to another host: `HomeFlow` stores the address before a Session can arrive, another address forgets the Session, and a 401 forgets the token. Never log tokens, codes, answers of a passkey, the password of the Backup or the key of its provider, and never put them into a `Failure`, a saved state or a data class of ours. The window refuses screenshots while the password of the Backup is visible.
