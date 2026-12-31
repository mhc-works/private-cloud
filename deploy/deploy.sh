#!/usr/bin/env bash
# The one command for the first installation and for every update of the stack on the Pi. It updates the clone, creates
# the .env with generated passwords, asks for missing values, starts the newest version with its migrations, checks the
# status and keeps logrotate and fail2ban up to date. Running it again is safe.
# Run it in the clone on the Pi as a normal user; it calls sudo for Docker and for files in /etc.
#   deploy/deploy.sh [version]    version = tag of the Core image (such as sha-0a1b2c3 or 1.2.3); default: the newest published
# With CHECK_ONLY=1 it checks only the .env and changes nothing. The last line is "OK" or "ERROR: ...".
set -euo pipefail

fail() { echo "ERROR: $*"; exit 1; }
note() { echo "- $*"; }
is_interactive() { [ -t 0 ]; }

[ "$(id -u)" -ne 0 ] || fail "do not start this script with sudo: the clone belongs to the normal user"

deploy_directory="$(cd "$(dirname "$0")" && pwd)"
environment_file="$deploy_directory/.env"
compose=(sudo docker compose -f "$deploy_directory/docker-compose.yml")
version="${1:-}"
GIT_TIMEOUT=1m
IMAGE_PULL_TIMEOUT=10m
LOGIN_TIMEOUT=5m
STACK_START_TIMEOUT=15m # includes the download of Postgres and nginx at the first start
DATABASE_START_TIMEOUT_SECONDS=180
RETRY_DELAYS_SECONDS=(0 3 10)
IMAGE_TAG_COMMIT_LENGTH=7 # docker/metadata-action in .github/workflows/core-image.yml: sha-<7 characters>
COMMITS_TO_SEARCH=50
PACKAGE_DOWNLOAD_TIMEOUT_SECONDS=30 # only for the network: a killed installation would leave dpkg half configured

database_password_variables=(CORE_DB_ADMIN_PASSWORD CORE_DB_PASSWORD CORE_DB_BACKUP_PASSWORD)
BACKUP_USER_ID=70 # postgres in the image of the Backup

# --- Update the clone -----------------------------------------------------------------------------------------------
# Then start again with the new script; the variable prevents a loop.
if [ -z "${CHECK_ONLY:-}" ] && [ -z "${CLONE_IS_UPDATED:-}" ]; then
  pulled=no
  for delay in "${RETRY_DELAYS_SECONDS[@]}"; do
    sleep "$delay"
    if timeout --foreground "$GIT_TIMEOUT" git -C "$deploy_directory" pull --ff-only --quiet; then pulled=yes; break; fi
  done
  [ "$pulled" = yes ] || fail "git pull failed (message above: no network, or local changes in the clone?)"
  note "clone updated: $(git -C "$deploy_directory" rev-parse --short HEAD)"
  CLONE_IS_UPDATED=1 exec "$deploy_directory/deploy.sh" "$@"
fi

# --- Create and complete the .env -----------------------------------------------------------------------------------
configured() { # value of a variable without quotation marks and carriage return; the last line counts, as in Compose
  grep "^$1=" "$environment_file" | tail -n 1 | cut -d= -f2- | tr -d '"\r' || true
}
set_value() { # variable, value without the characters | & \ ; through stdin, so that `ps` never shows a password
  if grep -q "^$1=" "$environment_file"; then
    printf 's|^%s=.*|%s=%s|\n' "$1" "$1" "$2" | sed -i -f - "$environment_file"
  else
    [ -z "$(tail -c 1 "$environment_file")" ] || echo >> "$environment_file" # the last line may lack its line end
    printf '%s=%s\n' "$1" "$2" >> "$environment_file"
  fi
}
matches() { grep -Eqx "$2" <<< "$1"; } # value, regular expression for the whole value
ask() { # variable, regular expression, question; Enter skips it
  local answer
  [ -z "$(configured "$1")" ] && is_interactive || return 0
  while true; do
    read -rp "$3: " answer || fail "no answer for $1"
    [ -n "$answer" ] || return 0
    if matches "$answer" "$2"; then set_value "$1" "$answer"; return 0; fi
    echo "  This value is not valid."
  done
}

domain_regex='([a-z0-9]([a-z0-9-]*[a-z0-9])?\.)+[a-z0-9]([a-z0-9-]*[a-z0-9])?'
address_regex='([0-9]{1,3}\.){3}[0-9]{1,3}|[0-9A-Fa-f:]*:[0-9A-Fa-f:]*'
fingerprint_regex='([0-9A-Fa-f]{2}:?){32}'
backup_folder_regex='/[A-Za-z0-9._-]+(/[A-Za-z0-9._-]+)*/[A-Za-z0-9._-]+/[A-Za-z0-9._-]+'
fingerprints_regex=" *$fingerprint_regex *(, *$fingerprint_regex *)*"

if [ -z "${CHECK_ONLY:-}" ] && [ ! -e "$environment_file" ]; then
  install -m 600 "$deploy_directory/.env.example" "$environment_file"
  note ".env created"
fi
[ -f "$environment_file" ] || fail "$environment_file is missing (deploy/deploy.sh creates it)"
# Before the script writes a password into it
permissions=$(stat -c %a "$environment_file")
[ "$permissions" = 600 ] || fail ".env has permissions $permissions, expected 600 (chmod 600 $environment_file)"

if [ -z "${CHECK_ONLY:-}" ]; then
  for variable in "${database_password_variables[@]}"; do
    if [ -z "$(configured "$variable")" ]; then
      set_value "$variable" "$(openssl rand -hex 32)"
      note "$variable generated"
    fi
  done

  proxy_network=$(configured CORE_PROXY_NETWORK)
  proxy_network=${proxy_network:-$(sed -n 's/.*{CORE_PROXY_NETWORK:-\([^}]*\)}.*/\1/p' "$deploy_directory/docker-compose.yml")}
  proxy_container=$(sudo docker ps --format '{{.Names}} {{.Image}}' | awk '$2 ~ /\/nginx-proxy-manager(:|@|$)/ && !found++ { print $1 }')
  detected_proxy_address=""
  if [ -n "$proxy_container" ]; then
    detected_proxy_address=$(sudo docker inspect \
      --format "{{with index .NetworkSettings.Networks \"$proxy_network\"}}{{.IPAddress}}{{end}}" "$proxy_container")
  fi

  ask CORE_DOMAIN "$domain_regex" "Domain of the public site, such as app.example.org"
  if [ -z "$(configured CORE_PROXY_ADDRESS)" ] && [ -n "$detected_proxy_address" ]; then
    set_value CORE_PROXY_ADDRESS "$detected_proxy_address"
    note "CORE_PROXY_ADDRESS: $detected_proxy_address (found in the Docker network $proxy_network)"
  fi
  ask CORE_PROXY_ADDRESS "$address_regex" \
    "Address of the Nginx Proxy Manager in the Docker network $proxy_network, not in the home network"
  ask CORE_ANDROID_CERTIFICATE_FINGERPRINTS "$fingerprints_regex" \
    "SHA-256 fingerprint of the certificate of the Android App (Enter: later)"
  ask CORE_BACKUP_FOLDER "$backup_folder_regex" \
    "Folder for the Backup on a USB disk, such as /mnt/private-cloud-backup/disk/private-cloud (Enter: later)"
  backup_folder=$(configured CORE_BACKUP_FOLDER)
  if [ -n "$backup_folder" ]; then set_value CORE_BACKUP_MOUNTS "$(dirname "$(dirname "$backup_folder")")"; fi
  if [ -n "$detected_proxy_address" ] && [ "$detected_proxy_address" != "$(configured CORE_PROXY_ADDRESS)" ]; then
    note "WARNING: the Nginx Proxy Manager has the address $detected_proxy_address, not the CORE_PROXY_ADDRESS in .env: correct it there and run this script again"
  fi
fi

# --- Check the .env without printing secrets ------------------------------------------------------------------------
check_format() { # variable, regular expression for the whole value, expectation
  matches "$(configured "$1")" "$2" || fail "$1 is missing or invalid in .env (expected: $3)"
}

for variable in "${database_password_variables[@]}"; do
  check_format "$variable" '[A-Za-z0-9]+' "only letters and digits, for example from: openssl rand -hex 32"
done
[ -z "$(for variable in "${database_password_variables[@]}"; do configured "$variable"; done | sort | uniq -d)" ] \
  || fail "the passwords ${database_password_variables[*]} must differ"
check_format CORE_DOMAIN "$domain_regex" \
  "a domain in lower case, such as app.example.org"
check_format CORE_PROXY_ADDRESS "$address_regex" \
  "the address of the Nginx Proxy Manager in the proxy network"
if [ -z "$(configured CORE_ANDROID_CERTIFICATE_FINGERPRINTS)" ]; then
  note "CORE_ANDROID_CERTIFICATE_FINGERPRINTS is empty: the Android App cannot use passkeys, only the Web App can (deploy/README.md, Setup)"
else
  check_format CORE_ANDROID_CERTIFICATE_FINGERPRINTS "$fingerprints_regex" \
    "SHA-256 fingerprints such as AA:BB:..., separated by commas"
fi
if [ -n "$(configured CORE_BACKUP_FOLDER)" ]; then
  check_format CORE_BACKUP_FOLDER "$backup_folder_regex" "a folder directly on the disk: /<directory>/<mount point>/<folder>"
fi
home_network=$(CORE_HOME_NETWORK="$(configured CORE_HOME_NETWORK)" "$deploy_directory/home-network.sh") \
  || fail "the home network is invalid (message above; check CORE_HOME_NETWORK in .env)"
if [ -n "$home_network" ]; then
  note "home network for Setup and recovery: $(sed 's/ 1;$//' <<< "$home_network" | paste -sd ' ')"
else
  note "no home network found: Setup and recovery stay closed until CORE_HOME_NETWORK is set in .env"
fi
note ".env is valid"

[ -z "${CHECK_ONLY:-}" ] || { echo "OK (only checked)"; exit 0; }

# --- Pull the Core image --------------------------------------------------------------------------------------------
# `timeout` and `env` run under sudo: a normal user cannot stop a process of root, and sudo drops variables.
logged_in=no
pull_core_image() { # version -> status 1 if this image does not exist; another error ends the script
  local delay message
  for delay in "${RETRY_DELAYS_SECONDS[@]}"; do
    sleep "$delay"
    message=$(sudo timeout --foreground "$IMAGE_PULL_TIMEOUT" env CORE_VERSION="$1" "${compose[@]:1}" pull --quiet core core_backup 2>&1) \
      && return 0
    if grep -Eqi 'manifest unknown|manifest .*not found|: not found' <<< "$message"; then return 1; fi
    if grep -Eqi 'denied|unauthorized' <<< "$message"; then
      [ "$logged_in" = no ] && is_interactive || fail "no access to the Core image (sudo docker login ghcr.io with a token that has read:packages)"
      echo "The image is private. Log in with your GitHub name and, as password, a token that has read:packages."
      sudo timeout --foreground "$LOGIN_TIMEOUT" docker login ghcr.io || fail "the login to ghcr.io failed"
      logged_in=yes
      pull_core_image "$1" # with all attempts again
      return
    fi
  done
  fail "cannot pull the Core image $1: $message"
}

if [ -n "$version" ]; then
  case "$version" in *[!A-Za-z0-9._-]*) fail "invalid version: $version" ;; esac
  pull_core_image "$version" || fail "there is no Core image with the version $version"
else
  # Not every commit of main has an image: the CI skips it, still builds it, or failed. Take the newest that has one.
  commits=$(git -C "$deploy_directory" log --first-parent --max-count="$COMMITS_TO_SEARCH" --format=%H)
  for commit in $commits; do
    candidate="sha-${commit:0:$IMAGE_TAG_COMMIT_LENGTH}"
    if pull_core_image "$candidate"; then version="$candidate"; break; fi
    note "no image for $candidate (not needed, or the CI still builds it): trying the commit before"
  done
  [ -n "$version" ] || fail "no Core image for the last $COMMITS_TO_SEARCH commits (check the workflow Core image on GitHub)"
fi
# Only now: .env must never name an image that is missing, because the commands for codes use it too.
set_value CORE_VERSION "$version"
note "version of the Core: $version"

# --- Start the stack ------------------------------------------------------------------------------------------------
# Written on every run: after a change of the network (move, new IPv6 prefix) another run is enough.
printf '%s\n' "$home_network" > "$deploy_directory/nginx/generated/home-network.geo"

# The service of the Backup never creates its folder. The disk can be mounted only when somebody uses it, hence `ls`.
if [ -n "$backup_folder" ]; then
  backup_disk=$(dirname "$backup_folder")
  sudo ls "$backup_disk" >/dev/null 2>&1 || true
  # A mount point that waits for a missing disk refuses the folder. That must not stop an update of the Core.
  if mountpoint -q "$backup_disk" \
    && sudo install -d -m 700 -o "$BACKUP_USER_ID" -g "$BACKUP_USER_ID" "$backup_folder" 2>/dev/null; then
    note "folder for the Backup: $backup_folder"
  else
    note "WARNING: no writable disk is mounted at $backup_disk: the Backup to the disk fails until it is (deploy/README.md, Backup)"
  fi
fi

# Loads nginx and Postgres only if they are missing, so an outage of Docker Hub does not stop a deployment.
start_services() { sudo timeout --foreground "$STACK_START_TIMEOUT" "${compose[@]:1}" up -d "$@"; }

# Postgres takes the admin password only when it creates the database. Set it on every run, over the socket, which needs
# no password: so a new password in .env never locks the migrations out. Postgres logs no failed statement here.
start_services --wait --wait-timeout "$DATABASE_START_TIMEOUT_SECONDS" core_db \
  || fail "Postgres does not start (sudo docker logs private-cloud-db)"
printf "SET log_min_error_statement = panic; SET log_statement = none; ALTER ROLE postgres PASSWORD '%s';\n" \
  "$(configured CORE_DB_ADMIN_PASSWORD)" \
  | sudo docker exec -i private-cloud-db psql -q -U postgres -v ON_ERROR_STOP=1 >/dev/null \
  || fail "cannot set the admin password of Postgres (sudo docker logs private-cloud-db)"

# Runs the migrations too. --remove-orphans removes services that older versions of the stack had.
start_services --remove-orphans \
  || fail "the stack does not start (sudo docker compose -f $deploy_directory/docker-compose.yml logs)"

# `up` does not restart nginx when only files changed (git pull, home network). Fill in the templates again and reload;
# an invalid configuration leaves the running one in place. A new container needs a moment before it accepts a reload.
reload_nginx() {
  sudo docker exec private-cloud-nginx sh -c \
    '/docker-entrypoint.d/20-envsubst-on-templates.sh && nginx -t && nginx -s reload' >/dev/null 2>&1
}
for _ in $(seq 10); do
  reloaded=yes
  reload_nginx && break
  reloaded=no
  sleep 1
done
[ "$reloaded" = yes ] || fail "nginx does not load its configuration (sudo docker logs private-cloud-nginx; sudo docker exec private-cloud-nginx nginx -t)"
note "the stack is running"

status=$(sudo docker exec private-cloud-nginx curl -fsS -m 10 --retry 3 --retry-connrefused -H "Host: $(configured CORE_DOMAIN)" http://127.0.0.1/status) \
  || fail "the Core does not answer through nginx (sudo docker logs private-cloud-nginx)"
case "$status" in *'"status":"ok"'*) note "status: ok" ;; *) fail "the status is not ok: $status" ;; esac

# --- logrotate and fail2ban -----------------------------------------------------------------------------------------
# After the start of the stack, because the jail needs the log file of nginx.
install_file() { # source, target -> status 0 if the target changed
  ! sudo cmp -s "$1" "$2" || return 1
  sudo install -m 644 -o root -g root "$1" "$2" || fail "cannot write $2"
  note "$2 updated"
}

if command -v logrotate >/dev/null 2>&1; then
  install_file "$deploy_directory/logrotate/core-nginx" /etc/logrotate.d/core-nginx || true
  sudo logrotate -d /etc/logrotate.d/core-nginx >/dev/null 2>&1 \
    || fail "the logrotate configuration is invalid (sudo logrotate -d /etc/logrotate.d/core-nginx)"
  note "logrotate: configuration is valid"
else
  note "logrotate is not installed: nginx-log/access.log grows without limit (sudo apt-get install logrotate)"
fi

if ! command -v fail2ban-client >/dev/null 2>&1; then
  command -v apt-get >/dev/null 2>&1 || fail "fail2ban is missing and there is no apt-get: install fail2ban by hand"
  note "installing fail2ban"
  sudo apt-get -o "Acquire::http::Timeout=$PACKAGE_DOWNLOAD_TIMEOUT_SECONDS" -o Acquire::Retries=3 install -y fail2ban >/dev/null || fail "cannot install fail2ban (sudo apt-get install fail2ban)"
fi
fail2ban_changed=no
install_file "$deploy_directory/fail2ban/filter.d-core-failed-attempts.conf" \
  /etc/fail2ban/filter.d/core-failed-attempts.conf && fail2ban_changed=yes
install_file "$deploy_directory/fail2ban/jail.d-core.conf" /etc/fail2ban/jail.d/core.conf && fail2ban_changed=yes
if [ "$fail2ban_changed" = yes ]; then
  sudo fail2ban-client reload >/dev/null || fail "fail2ban does not load its configuration (sudo fail2ban-client -t)"
fi
sudo fail2ban-client status core-failed-attempts >/dev/null 2>&1 \
  || fail "the jail core-failed-attempts does not run (sudo fail2ban-client status)"
note "fail2ban: the jail core-failed-attempts runs"

# --- First User -----------------------------------------------------------------------------------------------------
case "$status" in
  *'"setup":"open"'*)
    answer=no
    if is_interactive && [ -n "$(configured CORE_ANDROID_CERTIFICATE_FINGERPRINTS)" ]; then
      read -rp "There is no User yet. Show a Setup Code now? It is valid for 15 minutes, and the App must reach the domain. [y/N]: " answer || true
    fi
    case "$answer" in
      y | Y) "${compose[@]}" run --rm core_migrate setup-code || fail "cannot issue a Setup Code" ;;
      *) note "no User yet: deploy/README.md, Setup" ;;
    esac
    ;;
esac

echo OK
