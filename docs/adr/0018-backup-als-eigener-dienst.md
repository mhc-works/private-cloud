# The Backup is a service of its own

The Private Cloud backs itself up: every night, encrypted, to a USB disk and to an S3 provider (#27). It covers only the Private Cloud and does not depend on other backups on the same Pi. The Admin sets everything in the Superapp. `.env` names only the folder on the disk, because only the Pi can mount it.

## Decision

- **A service of its own.** The Core is reachable from the internet. It must not know the disk, the access to the provider or the password of the Backup. The service has its own container without an open port. The Core leaves settings and requests in the database, and the service looks there every five seconds.
- **restic as a Building Block.** It encrypts, stores only what changed, removes old Backups by their age and speaks S3. The image pins its version by digest. Without the Private Cloud, restic alone can still read a Backup with the password.
- **A dump, never the data directory.** The service writes a complete dump with `pg_dump`, reads it once and counts the rows of each table at the same moment. A copy of the files of a running Postgres can be damaged without a sign.
- **Its own role in Postgres.** `core_backup` reads everything, because a Backup is everything. It writes only the state and the results of the Backup.
- **Secrets that the Core can only write.** The Core sets the password of the Backup and the secret key of the provider, but Postgres refuses to let it read them. Whoever takes over the Core later cannot read the Backups or their password. The Core creates the password and shows it once, so a Core that was taken over before that knows it. A Backup starts only after the Admin has confirmed that the password is stored elsewhere.
- **The page asks once who is there.** An unlocked phone in the wrong hands must not redirect the Backup. So the Android App asks for biometrics or the screen lock when the Admin opens the page "Backup", and again after more than 5 minutes in the background. A short absence keeps the page open, because the Admin stores the new password in the password manager. Until #58 every single change needed the passkey. That was a burden for the Admin, who had just signed in with it, and most changes only set the Backup up. The Web App will ask for the passkey when the page opens, and the Core will enforce that for Sessions of a browser (#48).
- **The last seven days always stay.** The service keeps every Backup of the last seven days, whatever the settings say. Otherwise a run after the restore of an older state, or short periods set by a Core that somebody took over, would remove the good Backups.
- **Protection against deletion at the provider.** The bucket keeps deleted and overwritten files for 30 days. The key on the Pi may write and hide files, but not delete a version for good. The check of the provider tries exactly that and warns.
- **A trial restore, weekly from the disk and monthly from the provider.** The service loads the newest Backup into a throw-away Postgres and compares the rows of each table. A Backup that nobody restored is a hope.
- **The restore replaces the whole database.** It fills a second database and exchanges the two at the end, so an error leaves the current one as it is. Sessions and codes are gone afterwards. Otherwise a device that was signed out in the meantime would have access again.
- **An ID for the state of the data.** Every restore changes it, and `GET /sync/changes` returns it. The change numbers alone do not show a restore: new changes can catch up with the numbers that a device remembers. A device that sees another ID fetches everything again and sends what the Core lacks. If the Core has also lost the User, for example after a new Setup, the device deletes nothing without asking, and offers to take over the Items into an account with the same name. Names are unique in the Core, so nobody with another name can take them over.

## Considered Options

- **Backup in the process of the Core:** Rejected. The password and the key would be in the process that answers the internet, and its image would need a shell and the tools of Postgres.
- **pgBackRest or WAL archiving:** Loses minutes instead of a day, but needs access to the data directory and more memory. One day is enough here.
- **Scripts and cron on the Pi:** Rejected. The Admin could neither set them in the Superapp nor see their result there.
- **Object Lock at the provider:** Rejected for now. restic could then not remove old Backups in time, and not every provider offers it.

## Consequences

- Whoever controls the service on the Pi can read the database and the Backups, and can prepare a Backup that runs commands in the database container when the Admin restores it. The protection against deletion at the provider still holds.
- Whoever controls the Core can switch the Backup off, choose another provider, shorten the periods after the first seven days, and falsify the results it shows. Another provider gets only encrypted data.
- In the Android App the device checks who is there, not the Core. For the Core the Session of the Admin is enough to change the Backup. The lock protects against an unlocked phone in other hands, not against somebody who has the token of the Session. Before the first Backup, such a person could set a password and a provider of their own, and read what the service sends there. After it the password is fixed. If a client sends a confirmation with the passkey, the Core still checks it.
- A device without a screen lock cannot open the page.
- If the password is lost, nobody can read the Backups.
- What a User deletes for good stays in the encrypted Backups for up to seven months with the default settings.
- After a restore, passkeys that were deleted since the Backup are valid again. The command reminds the Admin of that.
- The image of the Backup needs the same major version of Postgres as the stack.
- Attachments, once they exist outside the database, must become part of the Backup.
