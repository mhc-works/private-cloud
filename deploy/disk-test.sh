#!/usr/bin/env bash
# Tests the disk of the Backup (disk/) with the real systemd of this machine, with the containers of docker-compose.yml and
# with disks that are files. It installs units and mounts disks, so it runs only on a throw-away machine such as the
# runner of the CI, never on the Pi, and deploy.sh never calls it.
# Every disk is a file that this script created. Before each step that writes to a disk it checks that again and stops
# if the disk is anything else.
# Usage: sudo --preserve-env=CI deploy/disk-test.sh <image:tag of the Core> <image:tag of the Backup>
# The last line is "OK" or "ERROR: ...".
set -euo pipefail
cd "$(dirname "$0")/.."

refuse() { echo "ERROR: $*"; exit 1; }
[ "${CI:-}" = true ] || refuse "this test runs only on a throw-away machine (CI=true)"
[ "$(id -u)" = 0 ] || refuse "this test needs root"
[ $# = 2 ] || refuse "usage: deploy/disk-test.sh <image of the Core> <image of the Backup>"
if grep -qi raspberry /proc/device-tree/model 2>/dev/null; then refuse "this is a Raspberry Pi"; fi
for path in /opt/private-cloud /var/lib/private-cloud-disk /mnt/private_cloud /etc/systemd/system/private-cloud-disk.service; do
  [ ! -e "$path" ] || refuse "$path exists: the Private Cloud is installed here"
done
[ -d /run/systemd/system ] || refuse "systemd does not run here"

run="core-disk-$$"
# shellcheck source=deploy/test-stack.sh
source deploy/test-stack.sh "$@"
# The containers of the Backup keep the mounts of docker-compose.yml here.
sed -i 's|volumes: !override \[core_backup_work:.*\]|labels: {test: disk}|' "$work_directory/override.yml"

MOUNT_POINT=/mnt/private_cloud/backup
REQUEST=/var/lib/private-cloud-disk-request/choice
STATE_DIRECTORY=/var/lib/private-cloud-disk
USER_ID=70
IDLE_SECONDS=5 # instead of 10 minutes
password="onlyForTheTestDisk"
invented_system=/run/private-cloud-disk-test # what the disk helper sees as sysfs
exposed=/mnt/private-cloud-disk-test         # a second place where the whole disk is mounted for the attempts
other_service="$work_directory/other"        # where the other Backup mounts the disk
fstab_before=$(sha256sum /etc/fstab)
declare -A device_of=() # name of the disk -> its loop device

stop_everything() {
  "${compose[@]}" down --volumes --timeout 1 >/dev/null 2>&1 || true
  systemctl stop mnt-private_cloud-backup.automount mnt-private_cloud-backup.mount run-private_cloud-whole_disk.mount >/dev/null 2>&1 || true
  local mount_point device
  for mount_point in "$exposed" "$other_service"; do
    if mountpoint -q "$mount_point"; then umount "$mount_point" || true; fi
  done
  for device in "${device_of[@]}"; do losetup --detach "$device" 2>/dev/null || true; done
  systemctl disable --quiet mnt-private_cloud-backup.automount 2>/dev/null || true
  rm -rf /etc/systemd/system/private-cloud-disk.service.d /etc/systemd/system/mnt-private_cloud-backup.automount.d \
    /usr/local/lib/private-cloud /var/lib/private-cloud-disk /var/lib/private/private-cloud-disk \
    /var/lib/private-cloud-disk-request /run/private-cloud-disk-test
  local unit
  for unit in deploy/disk/*.{service,mount,automount}; do rm -f "/etc/systemd/system/${unit##*/}"; done
  rmdir "$exposed" "$MOUNT_POINT" /mnt/private_cloud /run/private_cloud/whole_disk /run/private_cloud 2>/dev/null || true
  systemctl daemon-reload
}
trap 'stop_everything; if ! mountpoint -q "$other_service"; then clean_up; fi' EXIT

# --- Disks that are files -------------------------------------------------------------------------------------------
own_device() { # name -> its device, only if the file of this script is behind it
  local device="${device_of[$1]}"
  [ "$(losetup --noheadings --output BACK-FILE "$device")" = "$work_directory/$1.img" ] \
    || fail "$device is not the test disk $1: nothing was written to it"
  echo "$device"
}
plug_in() { # name: attaches the file; for the disk helper it is at USB
  local device number
  device=$(losetup --find --show "$work_directory/$1.img")
  device_of[$1]=$device
  number=${device##*/}
  mkdir -p "$invented_system/usb1/$number/holders"
  cat "/sys/class/block/$number/dev" > "$invented_system/usb1/$number/dev"
  cat "/sys/class/block/$number/size" > "$invented_system/usb1/$number/size"
  ln -sfn "$invented_system/usb1/$number" "$invented_system/class/$number"
  udevadm settle
}
pull_out() { # name
  local device
  device=$(own_device "$1")
  losetup --detach "$device"
  rm "$invented_system/class/${device##*/}"
  unset "device_of[$1]"
  udevadm settle
}
new_disk() { # name: a disk with an invented Backup of another service, which everybody may change
  local device
  truncate --size 256M "$work_directory/$1.img"
  plug_in "$1"
  device=$(own_device "$1")
  mkfs.ext4 -q -L "$1" "$device"
  mount "$device" "$other_service"
  mkdir -p "$other_service/other-backup/runs"
  head -c 1000000 /dev/urandom > "$other_service/other-backup/data"
  echo "of the other service" > "$other_service/other-backup/config"
  chmod -R a+rwX "$other_service"
  (cd "$other_service" && sha256sum other-backup/data other-backup/config) > "$work_directory/$1.sums"
  if [ "$1" = linked ]; then ln -s /etc "$other_service/private-cloud"; fi
  umount "$other_service"
  udevadm settle
}
expect_untouched() { # name
  local device
  device=$(own_device "$1")
  mount "$device" "$other_service"
  (cd "$other_service" && sha256sum --quiet --check "$work_directory/$1.sums") || fail "files of the other service changed"
  umount "$other_service"
}

mkdir -p "$other_service" "$invented_system/class"
for block_device in /sys/class/block/*; do
  ln -s "$(readlink -f "$block_device")" "$invented_system/class/${block_device##*/}"
done
new_disk first
new_disk second
new_disk linked

# --- Units ----------------------------------------------------------------------------------------------------------
install -d /usr/local/lib/private-cloud /mnt/private_cloud "${REQUEST%/*}"
install -m 755 deploy/disk/disk-helper /usr/local/lib/private-cloud/
install -m 644 deploy/disk/disk-folder.conf /usr/local/lib/private-cloud/
install -m 644 deploy/disk/*.{service,mount,automount} /etc/systemd/system/
helper_changes=/etc/systemd/system/private-cloud-disk.service.d
mkdir -p "$helper_changes" /etc/systemd/system/mnt-private_cloud-backup.automount.d
printf '[Service]\nBindReadOnlyPaths=%s:/sys/class/block\n' "$invented_system/class" > "$helper_changes/invented.conf"
printf '[Automount]\nTimeoutIdleSec=%s\n' "$IDLE_SECONDS" > /etc/systemd/system/mnt-private_cloud-backup.automount.d/idle.conf
systemctl daemon-reload
systemctl enable --quiet mnt-private_cloud-backup.automount

mounted_source() { # -> "<device> <directory on it>", or nothing. findmnt would use the folder and so keep it mounted.
  awk -v mount_point="$MOUNT_POINT" '$5 == mount_point && / - ext4 / { directory = $4; sub(/.* - ext4 /, ""); print $1 " " directory }' /proc/self/mountinfo
}
use_folder() { stat -c %u "$MOUNT_POINT/." 2>&1 || true; } # mounts the disk like the Backup
id_of() { awk -F'\t' -v name="$1" '$2 == name { print $1 }' "$STATE_DIRECTORY/disks"; }
request() { printf '%s\n' "$1" > "$REQUEST"; systemctl start private-cloud-disk.service 2>/dev/null; }
choose() { # name -> status 0 if the folder is ready
  request "$(id_of "$1")" || fail "the helper refuses the disk $1"
  rm "$REQUEST"
  systemctl start private-cloud-disk-folder.service 2>/dev/null || return 1
  systemctl start mnt-private_cloud-backup.automount
}
expect_unmounted() { # after the last use
  for _ in $(seq 60); do
    if [ -z "$(mounted_source)" ]; then return; fi
    sleep 1
  done
  fail "the disk stays mounted"
}

# --- The Backup service runs before there is a disk -----------------------------------------------------------------
sql() { "${compose[@]}" exec -T core_db psql -U postgres -d core -qtA -v ON_ERROR_STOP=1 -c "$1"; }
in_backup() { "${compose[@]}" exec -T core_backup sh -c "$1" 2>&1; }
back_up() { # -> the errors of the target, empty after a success
  sql "UPDATE core.backup_state SET run_requested_at = now()"
  for _ in $(seq 300); do
    if [ "$(sql "SELECT run_finished_at > run_requested_at FROM core.backup_state")" = t ]; then
      sql "SELECT concat_ws(' ', error, trial_error) FROM core.backup_targets WHERE target = 'disk'"
      return
    fi
    sleep 1
  done
  fail "the Backup does not end: $("${compose[@]}" logs --tail 20 core_backup 2>&1)"
}
wait_until_configured() { # t or f, what the service reports
  for _ in $(seq 30); do
    if [ "$(sql "SELECT disk_configured FROM core.backup_state")" = "$1" ]; then return; fi
    sleep 1
  done
  fail "the service does not report disk_configured = $1"
}
"${compose[@]}" up -d core_backup || fail "the Backup service does not start"
systemctl start mnt-private_cloud-backup.automount
expect "automatic mount without a chosen disk" "$(systemctl is-active mnt-private_cloud-backup.automount || true)" inactive
wait_until_configured f

# --- Choice ---------------------------------------------------------------------------------------------------------
systemctl start private-cloud-disk.service || fail "no list: $(journalctl -u private-cloud-disk -n 5 -o cat)"
expect "list of the disks" "$(cut -f 2- "$STATE_DIRECTORY/disks" | sort)" \
  $'first\t268435456\text4\tok\nlinked\t268435456\text4\tok\nsecond\t268435456\text4\tok'
first_id=$(id_of first)
for hostile in "$(own_device first)" "/dev/disk/by-uuid/$first_id" "../$first_id" 00000000-0000-0000-0000-000000000000 ""; do
  if request "$hostile"; then fail "the helper takes the request '$hostile'"; fi
done
rm "$REQUEST" && echo "$first_id" > "$work_directory/linked-request" && ln -s "$work_directory/linked-request" "$REQUEST"
if systemctl start private-cloud-disk.service 2>/dev/null; then fail "the helper follows a link"; fi
rm "$REQUEST" && mkfifo "$REQUEST"
if systemctl start private-cloud-disk.service 2>/dev/null; then fail "the helper reads a pipe"; fi
rm "$REQUEST"
[ ! -L "$STATE_DIRECTORY/device" ] || fail "a refused request chose a disk"

if choose linked; then fail "a link called private-cloud is taken for the folder"; fi
systemctl start mnt-private_cloud-backup.automount
expect "folder that is a link" "$(use_folder)" "*No such device*"

choose first || fail "the folder is not ready: $(journalctl -u 'private-cloud-disk*' -u '*private_cloud*' -n 20 -o cat)"
for _ in $(seq 10); do
  if ! mountpoint -q /run/private_cloud/whole_disk; then break; fi
  sleep 1
done
if mountpoint -q /run/private_cloud/whole_disk; then fail "the whole disk stays mounted"; fi
expect "owner of the folder" "$(use_folder)" "$USER_ID"
expect "what is mounted" "$(mounted_source)" "$(own_device first) /private-cloud"
for option in nosuid nodev noexec nosymfollow; do
  expect "mount option $option" ",$(findmnt --noheadings --types ext4 --output VFS-OPTIONS "$MOUNT_POINT")," "*,$option,*"
done

# --- What the helper and the container cannot do ----------------------------------------------------------------------
# The other service has the whole disk mounted at the same time, and there everybody may change its files.
first_device=$(own_device first)
mkdir "$exposed"
mount "$first_device" "$exposed"
device_numbers=$(stat -c '0x%t 0x%T' "$first_device")
cat > "$invented_system/attempts" <<ATTEMPTS
can() { if ( eval "\$1" ) >/dev/null 2>&1; then echo "possible: \$1"; fi; }
can 'head -c 1 $first_device | wc -c | grep -qx 1'
can 'exec 3<>$first_device'
can 'cat $exposed/other-backup/config'
can 'echo changed >> $exposed/other-backup/config'
can 'rm $exposed/other-backup/config'
can 'mknod /tmp/disk b $device_numbers'
can 'mount $first_device /tmp'
can 'umount $exposed'
can 'systemctl start private-cloud-disk-folder.service'
can 'systemctl stop mnt-private_cloud-backup.automount'
can 'touch /etc/systemd/system/invented.service'
can 'touch $MOUNT_POINT/file'
ATTEMPTS
# The control: root can do the first three, so the attempts are right.
expect "attempts of root" "$(head -n 4 "$invented_system/attempts" | bash | wc -l)" 3

printf '[Service]\nExecStart=\nExecStart=/usr/bin/bash %s\nStandardOutput=file:%s\n' \
  "$invented_system/attempts" "$invented_system/result" > "$helper_changes/attempts.conf"
systemctl daemon-reload
systemctl start private-cloud-disk.service || fail "the attempts do not run"
expect "attempts from the environment of the helper" "$(cat "$invented_system/result")" ""
rm "$helper_changes/attempts.conf"
systemctl daemon-reload

expect "attempts from the container of the Backup" "$(in_backup "
  can() { if ( eval \"\$1\" ) >/dev/null 2>&1; then echo \"possible: \$1\"; fi; }
  can 'cat $MOUNT_POINT/../other-backup/config'
  can 'echo changed >> $MOUNT_POINT/../other-backup/config'
  can 'rm $MOUNT_POINT/../other-backup/config'
  can 'cat $exposed/other-backup/config'
  can 'find / -name other-backup 2>/dev/null | grep -q .'
  can 'cat $first_device'
  can 'mknod /tmp/disk b $device_numbers'
  can 'mount $first_device /tmp'
  can 'umount $MOUNT_POINT'
  can 'touch $MOUNT_POINT/../file'")" ""
expect "folder in the container" "$(in_backup "touch $MOUNT_POINT/own && ls -A $MOUNT_POINT && rm $MOUNT_POINT/own")" own
umount "$exposed"
expect_untouched first

# --- Backup, Trial Restore and restore while another service uses the same disk -----------------------------------------
wait_until_configured t
(
  runs=0
  while [ ! -e "$work_directory/stop" ]; do
    mount "$first_device" "$other_service"
    (cd "$other_service" && sha256sum --quiet --check "$work_directory/first.sums")
    echo "$runs" > "$other_service/other-backup/runs/$runs"
    umount "$other_service"
    runs=$((runs + 1))
    sleep 0.2
  done
  echo "$runs" > "$work_directory/runs"
) &
other_backup=$!
sql "UPDATE core.backup_secrets SET password = '$password';
  UPDATE core.backup_settings SET enabled = true, disk_enabled = true, keep_days = 9"
expect "Backup beside the other service" "$(back_up)" ""
touch "$work_directory/stop"
wait "$other_backup" || fail "the other service cannot use its disk during our Backup"
[ "$(cat "$work_directory/runs")" -ge 3 ] || fail "the other service hardly ran during our Backup"
expect "Trial Restore" "$(sql "SELECT last_trial_success_at IS NOT NULL FROM core.backup_targets WHERE target = 'disk'")" t
sql "UPDATE core.backup_settings SET keep_days = 11"
restored=$(printf '1\n%s\n\n' "$password" | "${compose[@]}" run --rm -T core_restore 2>&1) || fail "the restore fails: $restored"
expect "restored value" "$(sql "SELECT keep_days FROM core.backup_settings")" 9
# The service looks for work every five seconds. That must not keep the disk mounted.
expect_unmounted

# --- Missing disk, another device name, restart -------------------------------------------------------------------------
pull_out first
expect "Backup without the disk" "$(back_up)" "disk_missing*"
for _ in $(seq 20); do use_folder >/dev/null; done
expect "automatic mount after many attempts" "$(systemctl is-active mnt-private_cloud-backup.automount || true)" active
truncate --size 1M "$work_directory/placeholder.img"
losetup "$first_device" "$work_directory/placeholder.img"
device_of[placeholder]=$first_device
plug_in first
[ "$(own_device first)" != "$first_device" ] || fail "the disk has the same device name again"
expect "Backup after the disk is back" "$(back_up)" ""

# After a restart of the Pi, Docker can be there before the automatic mount.
expect_unmounted
"${compose[@]}" stop core_backup
systemctl stop mnt-private_cloud-backup.automount
"${compose[@]}" start core_backup
systemctl start mnt-private_cloud-backup.automount
expect "Backup after a restart" "$(back_up)" ""

# --- Change of the disk -------------------------------------------------------------------------------------------------
choose second || fail "the folder on the second disk is not ready"
expect "Backup to the second disk" "$(back_up)" ""
expect "mounted after the change" "$(mounted_source)" "$(own_device second) /private-cloud"
expect_unmounted
for disk in first second linked; do expect_untouched "$disk"; done
first_device=$(own_device first)
mount "$first_device" "$other_service"
[ -f "$other_service/private-cloud/config" ] || fail "the Backups on the first disk are gone"
umount "$other_service"

[ "$(sha256sum /etc/fstab)" = "$fstab_before" ] || fail "/etc/fstab changed"
if systemctl show --property Wants,Requires,After mnt-private_cloud-backup.mount run-private_cloud-whole_disk.mount | grep fsck; then
  fail "a mount starts a check of the file system"
fi
echo OK
