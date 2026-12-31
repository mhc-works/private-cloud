#!/usr/bin/env bash
# Tests the disk of the Backup (disk/) with the real systemd of this machine, with the containers of docker-compose.yml and
# with disks that are files. It installs units and mounts disks, so it runs only on a throw-away machine such as the
# runner of the CI, never on the Pi, and deploy.sh never calls it.
# Every disk is a file that this script created. Before it formats, mounts or detaches a disk itself, it checks that again and
# stops if the disk is anything else. What the units may mount comes from an invented sysfs, which offers only these files.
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

USER_ID=70
IDLE_SECONDS=5 # instead of 10 minutes
password="onlyForTheTestDisk"
invented_system=/run/private-cloud-disk-test # what the disk helper sees as sysfs
exposed=/mnt/private-cloud-disk-test         # a second place where the whole disk is mounted for the attempts
other_service="$work_directory/other"        # where the other Backup mounts the disk
# The part of deploy.sh that installs the units, so this tests it too.
deploy_directory="$PWD/deploy"
note() { :; }
eval "$(grep '^BACKUP_USER_ID=' deploy/deploy.sh)"
eval "$(sed -n '/^install_file() {/,/^choose_disk() {/p' deploy/deploy.sh | sed '$d')"
FOLDER_TIMEOUT_SECONDS=40
fstab_before=$(sha256sum /etc/fstab)
declare -A device_of=() # name of the disk -> its loop device

stop_everything() {
  "${compose[@]}" down --volumes --timeout 1 >/dev/null 2>&1 || true
  systemctl stop private-cloud-disk.path private-cloud-disk-check.path mnt-private_cloud-backup.automount mnt-private_cloud-backup.mount run-private_cloud-whole_disk.mount >/dev/null 2>&1 || true
  local mount_point device
  for mount_point in "$exposed" "$other_service"; do
    if mountpoint -q "$mount_point"; then umount "$mount_point" || true; fi
  done
  for device in "${device_of[@]}"; do losetup --detach "$device" 2>/dev/null || true; done
  systemctl disable --quiet mnt-private_cloud-backup.automount private-cloud-disk.path private-cloud-disk-check.path 2>/dev/null || true
  rm -rf /etc/systemd/system/private-cloud-disk{,-check,-folder}.service.d /etc/systemd/system/mnt-private_cloud-backup.automount.d \
    /usr/local/lib/private-cloud /var/lib/private-cloud-disk /var/lib/private/private-cloud-disk \
    /var/lib/private-cloud-disk-request "$DISK_MOUNT_DIRECTORY" "$BACKUP_REQUEST_DIRECTORY" /run/private-cloud-disk-test /mnt/private_cloud/folder-ready
  local unit
  for unit in deploy/disk/*.{service,mount,automount,path}; do rm -f "/etc/systemd/system/${unit##*/}"; done
  rmdir "$exposed" "$BACKUP_MOUNT_POINT" /mnt/private_cloud /run/private_cloud/whole_disk /run/private_cloud 2>/dev/null || true
  systemctl daemon-reload
}
finish() {
  local status=$?
  if [ "$status" != 0 ]; then
    systemctl list-units --failed --no-legend --plain || true
    journalctl --no-pager --output=short-monotonic --lines=40 --priority=notice _PID=1 || true
  fi
  stop_everything
  if ! mountpoint -q "$other_service"; then clean_up; fi
  [ "$status" = 0 ] || echo "ERROR: the test stopped with status $status (cause above)"
}
trap finish EXIT

# --- Disks that are files -------------------------------------------------------------------------------------------
own_device() { # name -> its device, only if the file of this script is behind it
  local device="${device_of[$1]}"
  [ "$(losetup --noheadings --output BACK-FILE "$device")" = "$work_directory/$1.img" ] \
    || fail "$device is not the test disk $1: nothing was written to it" >&2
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
  if [ "$1" = foreign ]; then # a folder of another service that has the same name
    mkdir "$other_service/private-cloud"
    echo "of the other service" > "$other_service/private-cloud/config"
    chown -R 1234:1234 "$other_service/private-cloud"
    chmod 777 "$other_service/private-cloud"
    (cd "$other_service" && sha256sum private-cloud/config) >> "$work_directory/$1.sums"
  fi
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
new_disk foreign

# --- Units ----------------------------------------------------------------------------------------------------------
helper_changes=/etc/systemd/system/private-cloud-disk.service.d
check_changes=/etc/systemd/system/private-cloud-disk-check.service.d
folder_changes=/etc/systemd/system/private-cloud-disk-folder.service.d
mkdir -p "$helper_changes" "$check_changes" "$folder_changes" /etc/systemd/system/mnt-private_cloud-backup.automount.d
printf '[Service]\nBindReadOnlyPaths=%s:/sys/class/block\n' "$invented_system/class" \
  | tee "$helper_changes/invented.conf" > "$check_changes/invented.conf"
printf '[Automount]\nTimeoutIdleSec=%s\n' "$IDLE_SECONDS" > /etc/systemd/system/mnt-private_cloud-backup.automount.d/idle.conf
# A request from a run of deploy.sh that broke off must not choose a disk now.
mkdir "$(dirname "$DISK_REQUEST")"
blkid -s UUID -o value "$(own_device first)" > "$DISK_REQUEST"
install_disk_units
[ -e "$DISK_STATE_DIRECTORY/disks" ] || fail "deploy.sh makes no list"
[ ! -L "$DISK_STATE_DIRECTORY/device" ] || fail "a request that was left over chose a disk"

mounted_source() { # -> "<device> <directory on it>", or nothing. It does not touch the folder, so it cannot mount the disk again.
  awk -v mount_point="$BACKUP_MOUNT_POINT" '$5 == mount_point && / - ext4 / { directory = $4; sub(/.* - ext4 /, ""); print $1 " " directory }' /proc/self/mountinfo
}
use_folder() { stat -c %u "$BACKUP_MOUNT_POINT/." 2>&1 || true; } # mounts the disk like the Backup
id_of() { awk -F'\t' -v name="$1" '$2 == name { print $1 }' "$DISK_STATE_DIRECTORY/disks"; }
request() { printf '%s\n' "$1" > "$DISK_REQUEST"; systemctl start private-cloud-disk.service 2>/dev/null; }
choose() { # name -> status 0 if the folder is ready
  request "$(id_of "$1")" || fail "the helper refuses the disk $1"
  rm "$DISK_REQUEST"
  wait_for_folder || return 1
  systemctl start mnt-private_cloud-backup.automount
}
chosen_id() { basename "$(readlink "$DISK_STATE_DIRECTORY/device")"; }
expect_unmounted() { # after the last use
  for _ in $(seq 60); do
    if [ -z "$(mounted_source)" ]; then return; fi
    stat --file-system "$BACKUP_MOUNT_POINT" >/dev/null # like a monitoring service, which must not keep it mounted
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
ask_for_disk() { # ID, or nothing for a new list: what the Core writes for the Admin -> the error, empty after a success
  sql "UPDATE core.backup_state SET disk_requested_at = now(), requested_disk_id = nullif('${1:-}', '')"
  for _ in $(seq 180); do
    if [ "$(sql "SELECT disk_answered_request = disk_requested_at FROM core.backup_state")" = t ]; then
      sql "SELECT disk_request_error FROM core.backup_state"
      return
    fi
    sleep 1
  done
  fail "the service does not answer: $("${compose[@]}" logs --tail 20 core_backup 2>&1)"
}
reported() { sql "SELECT $1 FROM core.backup_state"; }
"${compose[@]}" up -d core_backup || fail "the Backup service does not start"
systemctl start mnt-private_cloud-backup.automount
expect "automatic mount without a chosen disk" "$(systemctl is-active mnt-private_cloud-backup.automount || true)" inactive
wait_until_configured f

# --- Choice ---------------------------------------------------------------------------------------------------------
expect "request for a list" "$(ask_for_disk)" ""
expect "disks that the service reports" "$(reported "jsonb_array_length(disks)")" 4
expect "list of the disks" "$(cut -f 2- "$DISK_STATE_DIRECTORY/disks" | sort)" \
  $'first\t268435456\text4\tok\nforeign\t268435456\text4\tok\nlinked\t268435456\text4\tok\nsecond\t268435456\text4\tok'
first_id=$(id_of first)
for hostile in "$(own_device first)" "/dev/disk/by-uuid/$first_id" "../$first_id" 00000000-0000-0000-0000-000000000000 ""; do
  if request "$hostile"; then fail "the helper takes the request '$hostile'"; fi
done
rm "$DISK_REQUEST" && echo "$first_id" > "$work_directory/linked-request" && ln -s "$work_directory/linked-request" "$DISK_REQUEST"
if systemctl start private-cloud-disk.service 2>/dev/null; then fail "the helper follows a link"; fi
rm "$DISK_REQUEST" && mkfifo "$DISK_REQUEST"
if systemctl start private-cloud-disk.service 2>/dev/null; then fail "the helper reads a pipe"; fi
rm "$DISK_REQUEST"
[ ! -L "$DISK_STATE_DIRECTORY/device" ] || fail "a refused request chose a disk"

if choose linked; then fail "a link called private-cloud is taken for the folder"; fi
systemctl start mnt-private_cloud-backup.automount
[ ! -L "$DISK_MOUNT_DIRECTORY/device" ] || fail "root releases a disk whose check failed"

# From the wish of the Admin in the database to the mounted folder. Before the first choice nothing is mounted on demand.
systemctl stop mnt-private_cloud-backup.automount
expect "choice of the first disk" "$(ask_for_disk "$first_id")" ""
expect "chosen disk" "$(chosen_id)" "$first_id"
expect "automatic mount after the choice" "$(systemctl is-active mnt-private_cloud-backup.automount)" active
expect "disk that the service reports" "$(reported "disk_configured AND chosen_disk_name = 'first' AND chosen_disk_free_bytes > 0")" t
expect "requests that stay" "$(ls -A "$BACKUP_REQUEST_DIRECTORY")" ""
for _ in $(seq 10); do
  if ! mountpoint -q /run/private_cloud/whole_disk; then break; fi
  sleep 1
done
if mountpoint -q /run/private_cloud/whole_disk; then fail "the whole disk stays mounted"; fi
expect "owner of the folder" "$(use_folder)" "$USER_ID"
expect "what is mounted" "$(mounted_source)" "$(own_device first) /private-cloud"
for option in nosuid nodev noexec nosymfollow; do
  expect "mount option $option" ",$(findmnt --noheadings --types ext4 --output VFS-OPTIONS "$BACKUP_MOUNT_POINT")," "*,$option,*"
done

# --- What the helper and the container cannot do ----------------------------------------------------------------------
# The other service has the whole disk mounted at the same time, and there everybody may change its files.
first_device=$(own_device first)
system_uuid=$(findmnt --noheadings --output UUID / || true)
mkdir "$exposed"
expect_unmounted
mount "$first_device" "$exposed"
other_options() { findmnt --noheadings --output VFS-OPTIONS,FS-OPTIONS --mountpoint "$exposed"; }
options_alone=$(other_options)
umount "$exposed"
use_folder >/dev/null # ours is there first
mount "$first_device" "$exposed"
[ -n "$(mounted_source)" ] || fail "our folder is not mounted beside the other service"
expect "options of the other service beside ours" "$(other_options)" "$options_alone"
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
can 'touch $BACKUP_MOUNT_POINT/file'
can 'touch $DISK_MOUNT_DIRECTORY/file'
ATTEMPTS
# io_uring opens, writes and deletes files past a filter for system calls. 425 is io_uring_setup, -1 1 means: not permitted.
cat > "$invented_system/io_uring.py" <<'IO_URING'
import ctypes
libc = ctypes.CDLL(None, use_errno=True)
print("io_uring:", libc.syscall(425, 1, ctypes.create_string_buffer(120)), ctypes.get_errno())
IO_URING
echo "/usr/bin/python3 -I $invented_system/io_uring.py" >> "$invented_system/attempts"
# The control: root can do the first three, so the attempts are right.
expect "attempts of root" "$(head -n 4 "$invented_system/attempts" | bash | wc -l)" 3

printf '[Service]\nExecStart=\nExecStart=/usr/bin/bash %s\nStandardOutput=file:%s\n' \
  "$invented_system/attempts" "$invented_system/result" > "$helper_changes/attempts.conf"
systemctl daemon-reload
systemctl start private-cloud-disk.service || fail "the attempts do not run"
expect "attempts from the environment of the helper" "$(cat "$invented_system/result")" "io_uring: -1 1"
rm "$helper_changes/attempts.conf"
systemctl daemon-reload


# The folder service must reach the whole disk, but not with io_uring, and nothing there can be deleted or renamed.
other_config=/run/private_cloud/whole_disk/other-backup/config
printf 'can() { if ( eval "$1" ) >/dev/null 2>&1; then echo "possible: $1"; fi; }\n%s\n%s\n%s\n%s\n' \
  "can 'cat $other_config'" "can 'rm $other_config'" "can 'mv $other_config $other_config.old'" \
  "/usr/bin/python3 -I $invented_system/io_uring.py" > "$invented_system/folder-attempts"
printf '[Unit]\nOnSuccess=\n[Service]\nExecStart=\nExecStart=/usr/bin/bash %s\nStandardOutput=file:%s\n' \
  "$invented_system/folder-attempts" "$invented_system/folder-result" > "$folder_changes/attempts.conf"
ln -sfn "/dev/disk/by-uuid/$first_id" "$DISK_MOUNT_DIRECTORY/candidate"
systemctl daemon-reload
systemctl start private-cloud-disk-folder.service || fail "the attempts of the folder service do not run"
expect "attempts from the environment of the folder service" "$(cat "$invented_system/folder-result")" \
  $'possible: cat *config\nio_uring: -1 1'
rm "$folder_changes/attempts.conf" "$DISK_MOUNT_DIRECTORY/candidate"
systemctl daemon-reload

# A helper that somebody took over can leave anything as its choice. Root releases nothing that is not on its own list.
image="$work_directory/planted.img"
truncate --size 16M "$image"
for proposal in "$image" "$first_device" "/dev/disk/by-uuid/../../${first_device##*/}" "/dev/disk/by-uuid/${system_uuid:-none}"; do
  ln -sfn "$proposal" "$DISK_STATE_DIRECTORY/device"
  if systemctl start private-cloud-disk-check.service 2>/dev/null; then fail "root accepts $proposal"; fi
  expect "links of root after $proposal" "$(ls -A "$DISK_MOUNT_DIRECTORY")" ""
done
expect "choice of the first disk after wrong ones" "$(ask_for_disk "$first_id")" ""

expect "attempts from the container of the Backup" "$(in_backup "
  can() { if ( eval \"\$1\" ) >/dev/null 2>&1; then echo \"possible: \$1\"; fi; }
  can 'cat $BACKUP_MOUNT_POINT/../other-backup/config'
  can 'echo changed >> $BACKUP_MOUNT_POINT/../other-backup/config'
  can 'rm $BACKUP_MOUNT_POINT/../other-backup/config'
  can 'cat $exposed/other-backup/config'
  can 'find / -name other-backup 2>/dev/null | grep -q .'
  can 'cat $first_device'
  can 'mknod /tmp/disk b $device_numbers'
  can 'mount $first_device /tmp'
  can 'umount $BACKUP_MOUNT_POINT'
  can 'touch $BACKUP_MOUNT_POINT/../file'")" ""
# --- A Backup service that somebody took over -------------------------------------------------------------------------
second_id=$(id_of second)
echo "$second_id" > "$invented_system/planted" # a request that is right, but only behind a link
until_helper_ran() { # command in the container that changes its directory for requests
  local listed_before
  listed_before=$(stat -c %y "$DISK_STATE_DIRECTORY/disks")
  in_backup "cd $BACKUP_REQUEST_DIRECTORY && rm -rf choice && $1" || fail "the container cannot do: $1"
  for _ in $(seq 40); do
    if [ "$(stat -c %y "$DISK_STATE_DIRECTORY/disks")" != "$listed_before" ]; then
      sleep 1 # for a second start of the helper
      return
    fi
    sleep 0.25
  done
  fail "the helper does not start after: $1"
}
for hostile in "echo $first_device > choice" "echo ../$second_id > choice" "echo /dev/disk/by-uuid/$second_id > choice" \
  "echo $system_uuid > choice" "echo $second_id $second_id > choice" "echo > choice" "mkdir choice" "mkfifo choice" \
  "ln -s $invented_system/planted choice" "ln -s /etc/shadow choice"; do
  until_helper_ran "$hostile"
  expect "chosen disk after '$hostile'" "$(chosen_id)" "$first_id"
  systemctl start private-cloud-disk.service || fail "deploy.sh gets no list after '$hostile'"
done
# Root installs the units again, as deploy.sh does on each run, and follows no link in the directory of the container.
victim="$invented_system/victim"
echo untouched > "$victim"
chmod 600 "$victim"
in_backup "cd $BACKUP_REQUEST_DIRECTORY && rm -rf choice && ln -s $victim choice && ln -s $victim reload && ln -s ${victim%/*} directory && chmod 777 ."
prepared_at=$(stat -c %y /mnt/private_cloud/folder-ready)
install_disk_units
sleep 3
# Otherwise each run of deploy.sh would unmount the disk, also during a Backup.
expect "folder after deploy.sh" "$(stat -c %y /mnt/private_cloud/folder-ready)" "$prepared_at"
expect "file behind a planted link" "$(stat -c '%u %a' "$victim") $(cat "$victim")" "0 600 untouched"
expect "directory behind a planted link" "$(stat -c '%u' "${victim%/*}")" 0
expect "directory for requests" "$(stat -c '%u %a' "$BACKUP_REQUEST_DIRECTORY")" "$USER_ID 755"
in_backup "rm $BACKUP_REQUEST_DIRECTORY/*"
expect "attempts to change what the Pi reports" "$(in_backup "
  can() { if ( eval \"\$1\" ) >/dev/null 2>&1; then echo \"possible: \$1\"; fi; }
  can 'touch $DISK_STATE_DIRECTORY/disks'
  can 'ln -sf $first_device $DISK_STATE_DIRECTORY/device'
  can 'touch /mnt/private_cloud/folder-ready'
  can 'mv $BACKUP_REQUEST_DIRECTORY /var/lib/other'")" ""

# The most it can reach: a disk of the list, and there only the folder. Not even that if the folder is a link.
until_helper_ran "echo $(id_of linked) > choice"
expect "chosen disk of the container" "$(chosen_id)" "$(id_of linked)"
wait_for_folder && fail "the folder that is a link is ready"
expect "folder that is a link, in the container" "$(in_backup "ls -A $BACKUP_MOUNT_POINT/. || echo refused")" "*refused"
for _ in $(seq 30); do # the service reports it without a request of its own
  if [ "$(reported "disk_configured")" = f ]; then break; fi
  sleep 1
done
expect "disk without a usable folder" "$(reported "disk_configured")" f
expect "choice of the first disk again" "$(ask_for_disk "$first_id")" ""

expect "folder in the container" "$(in_backup "touch $BACKUP_MOUNT_POINT/own && ls -A $BACKUP_MOUNT_POINT && rm $BACKUP_MOUNT_POINT/own")" own
umount "$exposed"
expect_untouched first

# --- Backup, Trial Restore and restore while another service uses the same disk -----------------------------------------
wait_until_configured t
(
  runs=0
  while [ ! -e "$work_directory/stop" ]; do
    device=$(own_device first)
    mount "$device" "$other_service"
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
# The Pi does not see the open files of the container, but it cannot unmount the disk below them.
in_backup "exec 3> $BACKUP_MOUNT_POINT/own && sleep $((4 * IDLE_SECONDS)) && echo written >&3 && rm $BACKUP_MOUNT_POINT/own" > "$work_directory/open_file" &
open_file=$!
sleep $((3 * IDLE_SECONDS))
expect "disk below an open file of the container" "$(mounted_source)" "$(own_device first) /private-cloud"
wait "$open_file" || fail "the container cannot use its open file: $(cat "$work_directory/open_file")"
# The service looks for work every five seconds. That must not keep the disk mounted.
expect_unmounted

# --- A disk whose folder belongs to somebody else, chosen after a good one ---------------------------------------------------
foreign_state() {
  mount "$(own_device foreign)" "$exposed"
  (cd "$exposed" && find . -path ./lost+found -prune -o -printf '%p %m %U %G %s %T@\n' | sort && sha256sum private-cloud/config)
  umount "$exposed"
}
expect_nothing_of_foreign() { # when
  expect "foreign folder in the container $1" "$(in_backup "ls -A $BACKUP_MOUNT_POINT/. 2>/dev/null; cat $BACKUP_MOUNT_POINT/config 2>/dev/null; true")" ""
  expect "what is mounted $1" "$(mounted_source)" ""
}
foreign_before=$(foreign_state)
expect "choice of a disk with a foreign folder" "$(ask_for_disk "$(id_of foreign)")" not_usable
expect_nothing_of_foreign "after the choice"
expect "Backup to a disk with a foreign folder" "$(back_up)" "disk_missing*"
expect_nothing_of_foreign "after a Backup"
systemctl stop mnt-private_cloud-backup.automount
systemctl start mnt-private_cloud-backup.automount
expect_nothing_of_foreign "after another start of the automatic mount"
expect "foreign folder" "$(foreign_state)" "$foreign_before"
expect "choice of the first disk after the foreign one" "$(ask_for_disk "$first_id")" ""
expect "Backup after a good choice" "$(back_up)" ""
expect_unmounted

# --- Missing disk, another device name, restart -------------------------------------------------------------------------
pull_out first
expect "list without the disk" "$(ask_for_disk)" ""
expect "chosen disk that is missing" "$(reported "disks::text NOT LIKE '%' || chosen_disk_id || '%' AND chosen_disk_name = 'first'")" t
expect "choice of a disk that is missing" "$(ask_for_disk "$first_id")" not_listed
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
expect_unmounted
expect "list that touches no disk" "$(ask_for_disk)$(mounted_source)" ""
expect "choice of the second disk" "$(ask_for_disk "$second_id")" ""
expect "results of the second disk" "$(sql "SELECT last_run_at IS NULL FROM core.backup_targets WHERE target = 'disk'")" t
expect "Backup to the second disk" "$(back_up)" ""
expect "mounted after the change" "$(mounted_source)" "$(own_device second) /private-cloud"
expect_unmounted
for disk in first second linked foreign; do expect_untouched "$disk"; done
first_device=$(own_device first)
mount "$first_device" "$other_service"
[ -f "$other_service/private-cloud/config" ] || fail "the Backups on the first disk are gone"
umount "$other_service"

# The way of deploy.sh, back to the first disk
choose first || fail "the folder is not ready: $(journalctl -u 'private-cloud-disk*' -u '*private_cloud*' -n 20 -o cat)"
expect "owner of the folder after deploy.sh" "$(use_folder)" "$USER_ID"
expect "what is mounted after deploy.sh" "$(mounted_source)" "$(own_device first) /private-cloud"

[ "$(sha256sum /etc/fstab)" = "$fstab_before" ] || fail "/etc/fstab changed"
if systemctl show --property Wants,Requires,After mnt-private_cloud-backup.mount run-private_cloud-whole_disk.mount | grep fsck; then
  fail "a mount starts a check of the file system"
fi
echo OK
