/* tslint:disable */
/* eslint-disable */
/**
 * 
 * @export
 * @interface AssetLink
 */
export interface AssetLink {
    /**
     * 
     * @type {Array<string>}
     * @memberof AssetLink
     */
    relation: Array<string>;
    /**
     * 
     * @type {AssetLinkTarget}
     * @memberof AssetLink
     */
    target: AssetLinkTarget;
}
/**
 * 
 * @export
 * @interface AssetLinkTarget
 */
export interface AssetLinkTarget {
    /**
     * 
     * @type {string}
     * @memberof AssetLinkTarget
     */
    namespace: string;
    /**
     * 
     * @type {string}
     * @memberof AssetLinkTarget
     */
    package_name: string;
    /**
     * 
     * @type {Array<string>}
     * @memberof AssetLinkTarget
     */
    sha256_cert_fingerprints: Array<string>;
}
/**
 * 
 * @export
 * @interface Backup
 */
export interface Backup {
    /**
     * 
     * @type {BackupTargetStatus}
     * @memberof Backup
     */
    disk: BackupTargetStatus;
    /**
     * Missing in an older Core, where `deploy.sh` alone chooses the disk.
     * @type {BackupDiskChoice}
     * @memberof Backup
     */
    disk_choice?: BackupDiskChoice | null;
    /**
     * Whether a USB disk is chosen and the Pi has prepared the folder on it. Without it that target cannot be switched on.
     * @type {boolean}
     * @memberof Backup
     */
    disk_configured: boolean;
    /**
     * Whether an address at Healthchecks is set. The address itself is never returned. Missing in an older Core.
     * @type {boolean}
     * @memberof Backup
     */
    healthchecks_set?: boolean | null;
    /**
     * A run is going on or about to start.
     * @type {boolean}
     * @memberof Backup
     */
    is_running: boolean;
    /**
     * 
     * @type {BackupPasswordState}
     * @memberof Backup
     */
    password: BackupPasswordState;
    /**
     * `null` until the Admin enters one.
     * @type {BackupProvider}
     * @memberof Backup
     */
    provider: BackupProvider | null;
    /**
     * `null` without a provider.
     * @type {ProviderCheck}
     * @memberof Backup
     */
    provider_check: ProviderCheck | null;
    /**
     * 
     * @type {BackupTargetStatus}
     * @memberof Backup
     */
    s3: BackupTargetStatus;
    /**
     * 
     * @type {BackupSettings}
     * @memberof Backup
     */
    settings: BackupSettings;
}


/**
 * A USB disk that is connected to the Pi, mounted or not.
 * @export
 * @interface BackupDisk
 */
export interface BackupDisk {
    /**
     * 
     * @type {number}
     * @memberof BackupDisk
     */
    bytes: number;
    /**
     * 
     * @type {string}
     * @memberof BackupDisk
     */
    file_system: string;
    /**
     * Unique only without a `problem`.
     * @type {string}
     * @memberof BackupDisk
     */
    id: string;
    /**
     * The label of the file system, or the model.
     * @type {string}
     * @memberof BackupDisk
     */
    name: string;
    /**
     * `null` if the disk can be chosen.
     * @type {BackupDiskProblem}
     * @memberof BackupDisk
     */
    problem: BackupDiskProblem | null;
}


/**
 * The disks for the Backup, as the Pi listed them last.
 * @export
 * @interface BackupDiskChoice
 */
export interface BackupDiskChoice {
    /**
     * `null` until the Admin chooses one.
     * @type {ChosenBackupDisk}
     * @memberof BackupDiskChoice
     */
    chosen: ChosenBackupDisk | null;
    /**
     * 
     * @type {Array<BackupDisk>}
     * @memberof BackupDiskChoice
     */
    disks: Array<BackupDisk>;
    /**
     * `null` if the last request succeeded or is pending.
     * @type {BackupDiskError}
     * @memberof BackupDiskChoice
     */
    error: BackupDiskError | null;
    /**
     * The Pi has not answered the last `choose_backup_disk` or `reload_backup_disks` yet. During a run it waits for the end.
     * @type {boolean}
     * @memberof BackupDiskChoice
     */
    is_pending: boolean;
}


/**
 * Why the last request about the disk failed.
 * @export
 * @enum {string}
 */
export enum BackupDiskError {
    NoAnswer = 'no_answer',
    NotListed = 'not_listed',
    NotUsable = 'not_usable'
}

/**
 * Why nobody can choose a disk.
 * @export
 * @enum {string}
 */
export enum BackupDiskProblem {
    NotExt4 = 'not_ext4',
    IdNotUnique = 'id_not_unique'
}

/**
 * Why the last run for a target failed.
 * @export
 * @enum {string}
 */
export enum BackupError {
    DumpFailed = 'dump_failed',
    DiskMissing = 'disk_missing',
    DiskFull = 'disk_full',
    TargetFailed = 'target_failed',
    ProviderNotChecked = 'provider_not_checked',
    WrongPassword = 'wrong_password',
    CleanupFailed = 'cleanup_failed',
    NotRestorable = 'not_restorable',
    Interrupted = 'interrupted'
}

/**
 * 
 * @export
 * @enum {string}
 */
export enum BackupInterval {
    Every6Hours = 'every_6_hours',
    Every12Hours = 'every_12_hours',
    Daily = 'daily',
    Weekly = 'weekly'
}

/**
 * 
 * @export
 * @enum {string}
 */
export enum BackupPasswordState {
    Missing = 'missing',
    Confirmed = 'confirmed',
    InUse = 'in_use'
}

/**
 * Where the Backup leaves the house to. The folder belongs to the Backup alone.
 * @export
 * @interface BackupProvider
 */
export interface BackupProvider {
    /**
     * 
     * @type {string}
     * @memberof BackupProvider
     */
    access_key_id: string;
    /**
     * 
     * @type {string}
     * @memberof BackupProvider
     */
    bucket: string;
    /**
     * `https://` with a host name and, if needed, a port.
     * @type {string}
     * @memberof BackupProvider
     */
    endpoint: string;
    /**
     * Folder in the bucket, also with subfolders.
     * @type {string}
     * @memberof BackupProvider
     */
    folder: string;
    /**
     * 
     * @type {string}
     * @memberof BackupProvider
     */
    region: string;
}
/**
 * 
 * @export
 * @interface BackupSettings
 */
export interface BackupSettings {
    /**
     * Whether the Backup goes to the USB disk.
     * @type {boolean}
     * @memberof BackupSettings
     */
    disk_enabled: boolean;
    /**
     * 
     * @type {boolean}
     * @memberof BackupSettings
     */
    enabled: boolean;
    /**
     * 
     * @type {BackupInterval}
     * @memberof BackupSettings
     */
    interval: BackupInterval;
    /**
     * For this many days the last Backup of each day stays. All Backups of the last seven days stay in any case.
     * @type {number}
     * @memberof BackupSettings
     */
    keep_days: number;
    /**
     * 
     * @type {number}
     * @memberof BackupSettings
     */
    keep_months: number;
    /**
     * 
     * @type {number}
     * @memberof BackupSettings
     */
    keep_weeks: number;
    /**
     * Whether the Backup goes to the S3 provider.
     * @type {boolean}
     * @memberof BackupSettings
     */
    s3_enabled: boolean;
    /**
     * `HH:MM` in `time_zone`. The runs of a shorter interval follow from it.
     * @type {string}
     * @memberof BackupSettings
     */
    start_time: string;
    /**
     * Name in the IANA time zone database.
     * @type {string}
     * @memberof BackupSettings
     */
    time_zone: string;
}


/**
 * 
 * @export
 * @interface BackupTargetStatus
 */
export interface BackupTargetStatus {
    /**
     * `null` if the last run succeeded.
     * @type {BackupError}
     * @memberof BackupTargetStatus
     */
    error: BackupError | null;
    /**
     * Start of the last run; `null` before the first.
     * @type {string}
     * @memberof BackupTargetStatus
     */
    last_run_at: string | null;
    /**
     * Start of the last run that succeeded.
     * @type {string}
     * @memberof BackupTargetStatus
     */
    last_success_at: string | null;
    /**
     * The last trial restore: the service restores the newest Backup into a throw-away database, every week from the
     * disk and every month from the provider.
     * @type {string}
     * @memberof BackupTargetStatus
     */
    last_trial_at: string | null;
    /**
     * 
     * @type {string}
     * @memberof BackupTargetStatus
     */
    last_trial_success_at: string | null;
    /**
     * `null` if the last trial restore succeeded.
     * @type {BackupError}
     * @memberof BackupTargetStatus
     */
    trial_error: BackupError | null;
}


/**
 * 
 * @export
 * @interface BeginRecoveryRequest
 */
export interface BeginRecoveryRequest {
    /**
     * The Recovery Code from the Pi. Separators and case do not matter.
     * @type {string}
     * @memberof BeginRecoveryRequest
     */
    code: string;
}
/**
 * 
 * @export
 * @interface BeginSetupRequest
 */
export interface BeginSetupRequest {
    /**
     * The Setup Code from the Pi. Separators and case do not matter.
     * @type {string}
     * @memberof BeginSetupRequest
     */
    code: string;
    /**
     * Name of the first User, 1 to 64 characters without control characters. Outer spaces are removed.
     * @type {string}
     * @memberof BeginSetupRequest
     */
    name: string;
}
/**
 * 
 * @export
 * @interface ChangeBackupHealthchecksRequest
 */
export interface ChangeBackupHealthchecksRequest {
    /**
     * Without it the Core checks only the Admin.
     * @type {PasskeyConfirmation}
     * @memberof ChangeBackupHealthchecksRequest
     */
    confirmation?: PasskeyConfirmation | null;
    /**
     * `https://` with a host and, if needed, a port and a path, up to 500 characters. No user, query or fragment.
     * `null` removes the address. No operation ever returns it.
     * @type {string}
     * @memberof ChangeBackupHealthchecksRequest
     */
    url?: string | null;
}
/**
 * 
 * @export
 * @interface ChangeBackupProviderRequest
 */
export interface ChangeBackupProviderRequest {
    /**
     * Without it the Core checks only the Admin.
     * @type {PasskeyConfirmation}
     * @memberof ChangeBackupProviderRequest
     */
    confirmation?: PasskeyConfirmation | null;
    /**
     * 
     * @type {BackupProvider}
     * @memberof ChangeBackupProviderRequest
     */
    provider: BackupProvider;
    /**
     * The secret part of the key. No operation ever returns it.
     * @type {string}
     * @memberof ChangeBackupProviderRequest
     */
    secret_access_key: string;
}
/**
 * 
 * @export
 * @interface ChangeBackupSettingsRequest
 */
export interface ChangeBackupSettingsRequest {
    /**
     * Without it the Core checks only the Admin.
     * @type {PasskeyConfirmation}
     * @memberof ChangeBackupSettingsRequest
     */
    confirmation?: PasskeyConfirmation | null;
    /**
     * 
     * @type {BackupSettings}
     * @memberof ChangeBackupSettingsRequest
     */
    settings: BackupSettings;
}
/**
 * 
 * @export
 * @interface ChangedItem
 */
export interface ChangedItem {
    /**
     * The open Conflicts.
     * @type {Array<Conflict>}
     * @memberof ChangedItem
     */
    conflicts: Array<Conflict>;
    /**
     * 
     * @type {string}
     * @memberof ChangedItem
     */
    id: string;
    /**
     * 
     * @type {string}
     * @memberof ChangedItem
     */
    item_type: string;
    /**
     * 
     * @type {string}
     * @memberof ChangedItem
     */
    module: string;
    /**
     * 
     * @type {Revision}
     * @memberof ChangedItem
     */
    revision: Revision;
}
/**
 * 
 * @export
 * @interface Changes
 */
export interface Changes {
    /**
     * Names the state of the data in the Core. A restore of a Backup changes it. If it differs from the one that the
     * device remembers, the device does the same as with `reload_required`.
     * @type {string}
     * @memberof Changes
     */
    data_state: string;
    /**
     * More changes wait after `last_change`.
     * @type {boolean}
     * @memberof Changes
     */
    has_more: boolean;
    /**
     * Every Item once, in its current state.
     * @type {Array<ChangedItem>}
     * @memberof Changes
     */
    items: Array<ChangedItem>;
    /**
     * The `since` of the next request.
     * @type {number}
     * @memberof Changes
     */
    last_change: number;
    /**
     * `since` is higher than every number in the Core, for example after a restore. The device must fetch everything
     * again from 0 and then send what the Core lacks.
     * @type {boolean}
     * @memberof Changes
     */
    reload_required: boolean;
}
/**
 * 
 * @export
 * @interface ChooseBackupDiskRequest
 */
export interface ChooseBackupDiskRequest {
    /**
     * From `disk_choice.disks` of `get_backup`.
     * @type {string}
     * @memberof ChooseBackupDiskRequest
     */
    id: string;
}
/**
 * 
 * @export
 * @interface ChosenBackupDisk
 */
export interface ChosenBackupDisk {
    /**
     * After the choice or the last Backup. `null` if nobody could read it yet.
     * @type {number}
     * @memberof ChosenBackupDisk
     */
    free_bytes: number | null;
    /**
     * 
     * @type {string}
     * @memberof ChosenBackupDisk
     */
    id: string;
    /**
     * Whether it is in `disks` without a `problem`. If not, the Backup goes on by itself once that changes.
     * @type {boolean}
     * @memberof ChosenBackupDisk
     */
    is_connected: boolean;
    /**
     * `null` if the disk was never connected since the choice.
     * @type {string}
     * @memberof ChosenBackupDisk
     */
    name: string | null;
}
/**
 * 
 * @export
 * @interface CompleteRegistrationRequest
 */
export interface CompleteRegistrationRequest {
    /**
     * JSON text of the `RegistrationResponseJSON`, unchanged from the device.
     * @type {string}
     * @memberof CompleteRegistrationRequest
     */
    answer: string;
    /**
     * The value from the first step.
     * @type {string}
     * @memberof CompleteRegistrationRequest
     */
    ceremony: string;
    /**
     * Name for the device list, at most 64 characters. Control characters and outer spaces are removed.
     * @type {string}
     * @memberof CompleteRegistrationRequest
     */
    device_name?: string | null;
    /**
     * `false` for a browser that forgets the User with its tab: the Session then ends after 24 hours without use instead
     * of 90 days.
     * @type {boolean}
     * @memberof CompleteRegistrationRequest
     */
    is_persistent?: boolean;
}
/**
 * 
 * @export
 * @interface CompleteSignInRequest
 */
export interface CompleteSignInRequest {
    /**
     * JSON text of the `AuthenticationResponseJSON`, unchanged from the device.
     * @type {string}
     * @memberof CompleteSignInRequest
     */
    answer: string;
    /**
     * The value from `begin_sign_in`.
     * @type {string}
     * @memberof CompleteSignInRequest
     */
    ceremony: string;
    /**
     * Name for the device list, at most 64 characters. Control characters and outer spaces are removed.
     * @type {string}
     * @memberof CompleteSignInRequest
     */
    device_name?: string | null;
    /**
     * `false` for a browser that forgets the User with its tab: the Session then ends after 24 hours without use instead
     * of 90 days.
     * @type {boolean}
     * @memberof CompleteSignInRequest
     */
    is_persistent?: boolean;
}
/**
 * 
 * @export
 * @interface ConfirmBackupPasswordRequest
 */
export interface ConfirmBackupPasswordRequest {
    /**
     * Without it the Core checks only the Admin.
     * @type {PasskeyConfirmation}
     * @memberof ConfirmBackupPasswordRequest
     */
    confirmation?: PasskeyConfirmation | null;
    /**
     * The value from `create_backup_password`.
     * @type {string}
     * @memberof ConfirmBackupPasswordRequest
     */
    password_id: string;
}
/**
 * A place at which the User decides between what the current Revision has there and the other versions.
 * @export
 * @interface Conflict
 */
export interface Conflict {
    /**
     * The entry of the place; `null` for a field of the Item and for the whole Item.
     * @type {string}
     * @memberof Conflict
     */
    entry_id: string | null;
    /**
     * The field of the place; `null` for the whole entry and for the whole Item.
     * @type {string}
     * @memberof Conflict
     */
    field: string | null;
    /**
     * What the current Revision does not show, at least one, in the order in which the Core received them.
     * @type {Array<ConflictVersion>}
     * @memberof Conflict
     */
    versions: Array<ConflictVersion>;
}
/**
 * 
 * @export
 * @interface ConflictVersion
 */
export interface ConflictVersion {
    /**
     * The JSON value of the field, or the complete content for the whole Item; `null` if the version deletes the
     * place.
     * @type {string}
     * @memberof ConflictVersion
     */
    content: string | null;
    /**
     * When the Core received the latest Revision with this version.
     * @type {string}
     * @memberof ConflictVersion
     */
    created_at: string;
    /**
     * The format of `content`.
     * @type {string}
     * @memberof ConflictVersion
     */
    encoding: string;
    /**
     * For `resolves`.
     * @type {string}
     * @memberof ConflictVersion
     */
    id: string;
}
/**
 * 
 * @export
 * @enum {string}
 */
export enum CoreStatus {
    Ok = 'ok',
    Degraded = 'degraded'
}

/**
 * 
 * @export
 * @interface CreateBackupPasswordRequest
 */
export interface CreateBackupPasswordRequest {
    /**
     * Without it the Core checks only the Admin.
     * @type {PasskeyConfirmation}
     * @memberof CreateBackupPasswordRequest
     */
    confirmation?: PasskeyConfirmation | null;
}
/**
 * 
 * @export
 * @enum {string}
 */
export enum DatabaseStatus {
    Reachable = 'reachable',
    Unreachable = 'unreachable'
}

/**
 * An entry of the device list.
 * @export
 * @interface DeviceSession
 */
export interface DeviceSession {
    /**
     * 
     * @type {string}
     * @memberof DeviceSession
     */
    created_at: string;
    /**
     * `null` if the device gave no name.
     * @type {string}
     * @memberof DeviceSession
     */
    device_name: string | null;
    /**
     * 
     * @type {string}
     * @memberof DeviceSession
     */
    id: string;
    /**
     * The Session of this request.
     * @type {boolean}
     * @memberof DeviceSession
     */
    is_current: boolean;
    /**
     * Up to one minute behind.
     * @type {string}
     * @memberof DeviceSession
     */
    last_used_at: string;
}
/**
 * Why the Core rejected a request. The code is the only thing a client learns.
 * 
 * 401 and 403 mean a failed attempt: fail2ban counts them.
 * @export
 * @enum {string}
 */
export enum ErrorCode {
    InvalidInput = 'invalid_input',
    UnknownCeremony = 'unknown_ceremony',
    PasskeyRejected = 'passkey_rejected',
    NotSignedIn = 'not_signed_in',
    SignInRejected = 'sign_in_rejected',
    InvalidCode = 'invalid_code',
    AdminOnly = 'admin_only',
    ConfirmationRejected = 'confirmation_rejected',
    UnknownSession = 'unknown_session',
    UnknownOperation = 'unknown_operation',
    SetupCompleted = 'setup_completed',
    BackupNotReady = 'backup_not_ready',
    Internal = 'internal',
    Unavailable = 'unavailable'
}

/**
 * 
 * @export
 * @interface ErrorResponse
 */
export interface ErrorResponse {
    /**
     * 
     * @type {ErrorCode}
     * @memberof ErrorResponse
     */
    error: ErrorCode;
}


/**
 * The password of the Backup, shown only here.
 * @export
 * @interface NewBackupPassword
 */
export interface NewBackupPassword {
    /**
     * Names the password in `confirm_backup_password`.
     * @type {string}
     * @memberof NewBackupPassword
     */
    id: string;
    /**
     * 
     * @type {string}
     * @memberof NewBackupPassword
     */
    password: string;
}
/**
 * The answer of the passkey to `begin_confirmation`. It counts for one change.
 * @export
 * @interface PasskeyConfirmation
 */
export interface PasskeyConfirmation {
    /**
     * JSON text of the `AuthenticationResponseJSON`, unchanged from the device.
     * @type {string}
     * @memberof PasskeyConfirmation
     */
    answer: string;
    /**
     * The value from `begin_confirmation`.
     * @type {string}
     * @memberof PasskeyConfirmation
     */
    ceremony: string;
}
/**
 * 
 * @export
 * @interface PasskeyRegistration
 */
export interface PasskeyRegistration {
    /**
     * Names this ceremony in the second step. Valid for five minutes and one use.
     * @type {string}
     * @memberof PasskeyRegistration
     */
    ceremony: string;
    /**
     * JSON text of the `PublicKeyCredentialCreationOptions`, for the Credential Manager of the device.
     * @type {string}
     * @memberof PasskeyRegistration
     */
    options: string;
}
/**
 * 
 * @export
 * @interface PasskeySignIn
 */
export interface PasskeySignIn {
    /**
     * Names this ceremony in the second step. Valid for five minutes and one use.
     * @type {string}
     * @memberof PasskeySignIn
     */
    ceremony: string;
    /**
     * JSON text of the `PublicKeyCredentialRequestOptions`, for the Credential Manager of the device.
     * @type {string}
     * @memberof PasskeySignIn
     */
    options: string;
}
/**
 * The last check of the provider.
 * @export
 * @interface ProviderCheck
 */
export interface ProviderCheck {
    /**
     * `null` unless the check failed.
     * @type {ProviderError}
     * @memberof ProviderCheck
     */
    error: ProviderError | null;
    /**
     * Whether the bucket keeps deleted files. If it does not, a deleted Backup is gone, and the App warns. `null` unless
     * the check passed.
     * @type {boolean}
     * @memberof ProviderCheck
     */
    keeps_versions: boolean | null;
    /**
     * Whether the key can delete a kept file for good. If it can, an attacker on the Pi can too, and the App warns.
     * `null` unless the check passed.
     * @type {boolean}
     * @memberof ProviderCheck
     */
    key_deletes_versions: boolean | null;
    /**
     * 
     * @type {ProviderCheckState}
     * @memberof ProviderCheck
     */
    state: ProviderCheckState;
}


/**
 * 
 * @export
 * @enum {string}
 */
export enum ProviderCheckState {
    Pending = 'pending',
    Passed = 'passed',
    Failed = 'failed'
}

/**
 * Why the Backup does not work with the provider.
 * @export
 * @enum {string}
 */
export enum ProviderError {
    Unreachable = 'unreachable',
    UnknownBucket = 'unknown_bucket',
    WrongKey = 'wrong_key',
    MissingRights = 'missing_rights'
}

/**
 * 
 * @export
 * @enum {string}
 */
export enum PushOutcome {
    Accepted = 'accepted',
    Merged = 'merged',
    Conflict = 'conflict',
    Rejected = 'rejected'
}

/**
 * 
 * @export
 * @interface PushRequest
 */
export interface PushRequest {
    /**
     * In the order in which the device made them.
     * @type {Array<PushedRevision>}
     * @memberof PushRequest
     */
    revisions: Array<PushedRevision>;
}
/**
 * 
 * @export
 * @interface PushResponse
 */
export interface PushResponse {
    /**
     * One result per Revision, in the order of the request.
     * @type {Array<PushResult>}
     * @memberof PushResponse
     */
    results: Array<PushResult>;
}
/**
 * 
 * @export
 * @interface PushResult
 */
export interface PushResult {
    /**
     * 
     * @type {PushOutcome}
     * @memberof PushResult
     */
    outcome: PushOutcome;
    /**
     * `null` unless the outcome is `rejected`.
     * @type {Rejection}
     * @memberof PushResult
     */
    rejection: Rejection | null;
    /**
     * 
     * @type {string}
     * @memberof PushResult
     */
    revision_id: string;
}


/**
 * A Revision as a device sends it.
 * @export
 * @interface PushedRevision
 */
export interface PushedRevision {
    /**
     * The complete state of the Item, at most 256 KB, also if the Revision deletes the Item.
     * 
     * Module `checklists`, type `checklist`, encoding `json`:
     * `{"title": "Trip", "entries": [{"id": "<unique in the Item>", "text": "Passport", "checked": {"value": false,
     * "changed_at": 1767225600000}, "position": {"value": 1, "changed_at": 1767225600000}}]}`
     * 
     * - `checked` and `position` are Volatile Fields. `changed_at` is the time at which the User made the change, as an
     *   integer in milliseconds since the epoch. The Core replaces a time in the future with its own.
     * - The order of `entries` and of the fields means nothing and can change.
     * - The device keeps every field that it does not know, in the Item and in the entries. Numbers are 64-bit integers
     *   or doubles.
     * - Without an array `entries`, with two entries of the same `id`, with a Volatile Field of another form or with an
     *   `id` or a name of a field over 64 bytes the Core cannot merge the content: two simultaneous changes are then a
     *   Conflict of the whole Item.
     * @type {string}
     * @memberof PushedRevision
     */
    content: string;
    /**
     * Whether this Revision deletes the Item.
     * @type {boolean}
     * @memberof PushedRevision
     */
    deleted: boolean;
    /**
     * Names the format of `content`. The Core also keeps content in a format that it does not know.
     * @type {string}
     * @memberof PushedRevision
     */
    encoding: string;
    /**
     * Chosen by the device. Sending the same Revision again changes nothing.
     * @type {string}
     * @memberof PushedRevision
     */
    id: string;
    /**
     * Chosen by the device that creates the Item.
     * @type {string}
     * @memberof PushedRevision
     */
    item_id: string;
    /**
     * 
     * @type {string}
     * @memberof PushedRevision
     */
    item_type: string;
    /**
     * Lower-case letters, digits, `_`, `-`, `.` and `/`, like `item_type` and `encoding`.
     * @type {string}
     * @memberof PushedRevision
     */
    module: string;
    /**
     * The Revision on which the device made the change; `null` for a new Item.
     * @type {string}
     * @memberof PushedRevision
     */
    parent_id?: string | null;
    /**
     * The IDs of the Conflict versions on which the User decided. `content` has the result: the version that the Item
     * shows, another one, or both, the second one as a new entry. The parent is the Revision with which the device
     * fetched the versions. A version that is not named stays open. The Core ignores an ID that is not a version of
     * this Item.
     * @type {Array<string>}
     * @memberof PushedRevision
     */
    resolves?: Array<string>;
}
/**
 * 
 * @export
 * @enum {string}
 */
export enum Rejection {
    Invalid = 'invalid',
    TooLarge = 'too_large',
    UnknownParent = 'unknown_parent',
    IdTaken = 'id_taken',
    TooManyConflicts = 'too_many_conflicts'
}

/**
 * 
 * @export
 * @interface Revision
 */
export interface Revision {
    /**
     * 
     * @type {string}
     * @memberof Revision
     */
    content: string;
    /**
     * When the Core received or made it.
     * @type {string}
     * @memberof Revision
     */
    created_at: string;
    /**
     * 
     * @type {boolean}
     * @memberof Revision
     */
    deleted: boolean;
    /**
     * 
     * @type {string}
     * @memberof Revision
     */
    encoding: string;
    /**
     * 
     * @type {string}
     * @memberof Revision
     */
    id: string;
    /**
     * The Revision of a device that the Core merged into `parent_id`; `null` without a merge.
     * @type {string}
     * @memberof Revision
     */
    merged_parent_id: string | null;
    /**
     * `null` for the first Revision of the Item.
     * @type {string}
     * @memberof Revision
     */
    parent_id: string | null;
}
/**
 * 
 * @export
 * @interface SessionToken
 */
export interface SessionToken {
    /**
     * Token of the new Session. The Core shows it only here.
     * @type {string}
     * @memberof SessionToken
     */
    token: string;
}
/**
 * `open`: there is no User yet. `unknown`: the database cannot tell.
 * @export
 * @enum {string}
 */
export enum SetupStatus {
    Open = 'open',
    Completed = 'completed',
    Unknown = 'unknown'
}

/**
 * 
 * @export
 * @interface StatusResponse
 */
export interface StatusResponse {
    /**
     * 
     * @type {DatabaseStatus}
     * @memberof StatusResponse
     */
    database: DatabaseStatus;
    /**
     * 
     * @type {SetupStatus}
     * @memberof StatusResponse
     */
    setup: SetupStatus;
    /**
     * 
     * @type {CoreStatus}
     * @memberof StatusResponse
     */
    status: CoreStatus;
}


/**
 * 
 * @export
 * @interface User
 */
export interface User {
    /**
     * 
     * @type {string}
     * @memberof User
     */
    id: string;
    /**
     * 
     * @type {string}
     * @memberof User
     */
    name: string;
    /**
     * 
     * @type {UserRole}
     * @memberof User
     */
    role: UserRole;
}


/**
 * 
 * @export
 * @enum {string}
 */
export enum UserRole {
    Admin = 'admin',
    User = 'user'
}

