#!/usr/bin/env bash
# The stack of docker-compose.yml in a separate Compose project, for tests: smoke-test.sh and web/scripts/browser-test.sh
# read this file with `source`, at the root of the repo and with `run` as the name of the project. Nothing publishes a port,
# and everything is removed at the end, also after a failure. A container plays the Nginx Proxy Manager (NPM).
# Arguments: [<image:tag of the Core> <image:tag of the Backup>]    Without them start_stack builds both.
built_image="$run:test"
built_backup_image="$run-backup:test"
image="${1:-$built_image}"
backup_image="${2:-$built_backup_image}"
domain="app.example.org"
home_ranges="192.168.1.0/24,fd00:1234::/64"
home_client="192.168.1.20"
home_client_ipv6="fd00:1234::20"
outside_client="203.0.113.7"
# Invented fingerprint of a certificate; such a value is public.
fingerprint="00:01:02:03:04:05:06:07:08:09:0A:0B:0C:0D:0E:0F:10:11:12:13:14:15:16:17:18:19:1A:1B:1C:1D:1E:1F"
admin_password="onlyForTheTestAdmin"
backup_password="onlyForTheTestBackup"

work_directory=$(mktemp -d)
environment_file="$work_directory/.env"
compose=(docker compose -p "$run" --progress quiet --env-file "$environment_file"
  -f deploy/docker-compose.yml -f "$work_directory/override.yml")

fail() { echo "ERROR: $*"; exit 1; }
expect() { # description, actual text, glob pattern
  # shellcheck disable=SC2254 # the pattern must stay a pattern
  case "$2" in $3) ;; *) fail "$1: got '$2', expected '$3'" ;; esac
}
clean_up() {
  "${compose[@]}" down --volumes --timeout 1 >/dev/null 2>&1 || true
  docker rm -f "$run-proxy" >/dev/null 2>&1 || true
  docker network rm "$run-proxy" >/dev/null 2>&1 || true
  docker image rm "$built_image" "$built_backup_image" >/dev/null 2>&1 || true
  rm -rf "$work_directory"
}
trap clean_up EXIT
# The stack has one version for both images.
[ "${image##*:}" = "${backup_image##*:}" ] || fail "the two images need the same tag"

# --- Configuration --------------------------------------------------------------------------------------------------
write_environment_file() { # address of the proxy
  cat > "$environment_file" <<ENVIRONMENT
CORE_IMAGE=${image%:*}
CORE_BACKUP_IMAGE=${backup_image%:*}
CORE_VERSION=${image##*:}
CORE_DOMAIN=$domain
CORE_PROXY_ADDRESS=$1
CORE_PROXY_NETWORK=$run-proxy
CORE_DB_ADMIN_PASSWORD=$admin_password
CORE_DB_PASSWORD=onlyForTheTestCore
CORE_DB_BACKUP_PASSWORD=$backup_password
CORE_ANDROID_CERTIFICATE_FINGERPRINTS=$fingerprint
CORE_HOME_NETWORK=$home_ranges
ENVIRONMENT
  chmod 600 "$environment_file"
}
write_environment_file 192.0.2.1 # replaced as soon as the proxy has its address
mkdir "$work_directory/generated"
cat > "$work_directory/override.yml" <<OVERRIDE
# Generated names instead of the fixed ones, and no files on the host
services:
  core_db:
    container_name: !reset null
    volumes: [{type: tmpfs, target: /var/lib/postgresql/data}]
    healthcheck: {start_period: 30s, start_interval: 1s}
  core: {container_name: !reset null}
  core_backup:
    container_name: !reset null
    volumes: !override [core_backup_work:/var/lib/private-cloud-backup]
  core_restore:
    volumes: !override [core_backup_work:/var/lib/private-cloud-backup]
  core_nginx:
    container_name: !reset null
    volumes:
      - {type: tmpfs, target: /var/log/nginx}
      - {type: bind, source: $work_directory/generated, target: /etc/nginx/generated, read_only: true}
OVERRIDE

home_network() { CORE_HOME_NETWORK="$1" deploy/home-network.sh; }
container_id() { "${compose[@]}" ps -aq "$1"; }
issue_code() { "${compose[@]}" run --rm -T core_migrate "$@" 2>/dev/null; } # as the owner does on the Pi

start_stack() {
  if [ "$image" = "$built_image" ]; then
    docker build --quiet --tag "$image" --build-context web=web core >/dev/null || fail "the image of the Core does not build"
  fi
  if [ "$backup_image" = "$built_backup_image" ]; then
    docker build --quiet --tag "$backup_image" --target backup core >/dev/null || fail "the image of the Backup does not build"
  fi
  write_environment_file 192.0.2.1
  home_network "$home_ranges" > "$work_directory/generated/home-network.geo"
  chmod a+x "$work_directory"
  chmod -R a+rX "$work_directory/generated"

  docker network create "$run-proxy" >/dev/null
  nginx_image=$("${compose[@]}" config --images | grep '^nginx:') || fail "docker-compose.yml is invalid"
  docker run -d --name "$run-proxy" --network "$run-proxy" --entrypoint sleep "$nginx_image" 600 >/dev/null
  write_environment_file "$(docker inspect -f '{{range .NetworkSettings.Networks}}{{.IPAddress}}{{end}}' "$run-proxy")"

  # `up` returns when Postgres was healthy, the migration and the role setup succeeded, and the Core is healthy.
  "${compose[@]}" up -d || fail "the stack does not start: $("${compose[@]}" logs --tail 20 2>&1)"
}
