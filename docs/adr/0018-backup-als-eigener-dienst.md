# The Backup is a service of its own

The Private Cloud backs itself up: every night, encrypted, to a USB disk and to an S3 provider (#27). It covers only the Private Cloud and does not depend on other backups on the same Pi. The Admin sets everything in the Superapp. The disk is chosen from a list, in the Android App or in `deploy.sh`; the Web App follows with #48.

## Decision

- **A service of its own.** The Core is reachable from the internet. It must not know the disk, the access to the provider or the password of the Backup. The service has its own container without an open port. The Core leaves settings and requests in the database, and the service looks there every five seconds.
- **The disk belongs to others too.** Another Backup may use the same disk. These conditions come before every other decision, and the operating system enforces the first three for the disk helper and for the container of the Backup, not only our code:
  1. Nothing of the Private Cloud formats a disk or has access to the device file of one. systemd mounts it.
  2. Nothing reads, changes or deletes the files of others. The service sees only the folder `private-cloud`, never the disk.
  3. Another service can mount and unmount the disk at any time, also during our Backup.
  4. At least 10 % of the disk stay free. The service checks this before each run and limits how much restic repacks when it removes old Backups.
  5. No test touches a real disk. The test disks are files that the test creates and checks before it writes.
- **A disk helper that can only note a choice.** `deploy/disk/disk-helper` runs on the Pi outside of the containers. It lists the USB disks from what the kernel and udev say, and accepts only an ID that it just listed. Its whole result is a proposal: a symbolic link to the disk. It has no device files, no network, no capability and no way to talk to systemd: a program that may ask systemd for anything can do anything.
- **The choice goes through the database and a directory.** The Core never talks to the disk helper. It leaves the wish of the Admin in the database and refuses an ID that is not in the last list. Between two Backups the service writes the ID into a directory that belongs to its container alone, and systemd then starts the helper, which checks the ID against a new list. The service reads the answer from the state of the helper, read-only, and removes its request, so that a refused one has no effect later. Root never reads or writes in that directory, and systemd watches the directory instead of the file: a link planted there leads nowhere. `deploy.sh` has a directory of its own.
- **The list never touches a disk.** The free space is read only right after a choice or a Backup, when the disk is mounted anyway. Asking regularly would mount it again and again.
- **Root checks before it mounts.** Somebody could have taken the helper over, so systemd never mounts what the helper proposes. Root first reads a list of its own with the same program, and accepts the proposal only if it is the ID of a disk that can be chosen there: not an image file, a part of a RAID, a disk that is not on USB or the system disk. Then it checks the folder on the disk. Only after that does the disk get its release, a link in a directory that only root can change, and the automatic mount uses nothing else. A new choice first takes the release away. So a disk whose check failed never reaches the container, and after a failed choice no disk is in use until the next good one.
- **Fixed units do the rest.** An automatic mount shows only the folder (`X-mount.subdir`) and ends after 10 minutes without use. `nosymfollow` makes the kernel refuse a link in place of the folder; without it such a link would show the container any directory of the Pi. `systemd-tmpfiles` creates the folder. Only for that moment is the whole disk mounted, where no container sees it. The files of others are safe there because the service has no input: only fixed commands with a fixed configuration run. A filter for system calls also refuses to delete and rename, but it cannot refuse to open a file for writing. No unit checks or repairs a file system, and every option belongs to our mount point alone.
- **ext4 only.** It knows owners, and the kernel can mount it at two places at once without one disturbing the other.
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
- **More rights for the container of the Backup**, so that it mounts the disk itself: Rejected. It could then format it.
- **Mounting by the Core:** Rejected. It is reachable from the internet.
- **A line in `/etc/fstab`:** Rejected. The Admin had to find the UUID, the container saw the whole disk, and a program that changes this file can stop the Pi from starting.
- **Object Lock at the provider:** Rejected for now. restic could then not remove old Backups in time, and not every provider offers it.

## Consequences

- Whoever controls the service on the Pi can read the database and the Backups, and can prepare a Backup that runs commands in the database container when the Admin restores it. The protection against deletion at the provider still holds.
- Whoever controls the Core can switch the Backup off, choose another provider, shorten the periods after the first seven days, and falsify the results it shows. Another provider gets only encrypted data.
- Whoever controls the disk helper can choose another disk of the list, or take the release away from the chosen one. An empty folder `private-cloud` could appear on the other disk.
- The disk helper cannot see the usual places of mounted disks (`/mnt`, `/media`, `/srv`, `/opt`). That is a list and not everything: it needs the real `/`, `/boot` and `/var` to recognise the system disk. If another service mounts a disk elsewhere, a helper that somebody took over could read there what every user of the Pi may read. It can write nowhere except in its own state.
- The 10 % are a check of our service, not a limit of the kernel. Another service can fill the disk during a run, and somebody who controls the container of the Backup can fill it too.
- The kernel keeps one state per file system, however often it is mounted. While one service has the disk mounted for writing, another cannot mount it with `ro`, and the other way round. Options of the whole file system (`errors=`, `commit=`, `data=`) come from whoever mounts it first. We set none of them.
- A disk can carry the setting `errors=panic`, which stops the Pi when the file system is damaged. Only trusted disks belong on the Pi.
- While a copy of the chosen disk with the same ID is connected, no Backup goes to either of them: nobody could tell which one gets it.
- Whoever controls the Core or the service can choose another disk of the list. An empty folder `private-cloud` appears there, and new Backups go into it. The files of others on that disk and the Backups on the former disk stay out of reach.
- After a change of the disk its results start again: the page shows no Backup until the first one on the new disk.
- The disk needs util-linux 2.39 or newer on the Pi. An older `mount` ignores `X-mount.subdir` and would show the whole disk, so `deploy.sh` refuses it.
- In the Android App the device checks who is there, not the Core. For the Core the Session of the Admin is enough to change the Backup. The lock protects against an unlocked phone in other hands, not against somebody who has the token of the Session. Before the first Backup, such a person could set a password and a provider of their own, and read what the service sends there. After it the password is fixed. If a client sends a confirmation with the passkey, the Core still checks it.
- A device without a screen lock cannot open the page.
- If the password is lost, nobody can read the Backups.
- What a User deletes for good stays in the encrypted Backups for up to seven months with the default settings.
- After a restore, passkeys that were deleted since the Backup are valid again. The command reminds the Admin of that.
- The image of the Backup needs the same major version of Postgres as the stack.
- Attachments, once they exist outside the database, must become part of the Backup.
