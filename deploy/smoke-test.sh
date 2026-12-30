#!/usr/bin/env bash
# Starts the stack of docker-compose.yml in a separate Compose project and checks it through nginx. A container plays
# the Nginx Proxy Manager (NPM). Nothing publishes a port, and everything is removed at the end, also after a failure.
# Usage: deploy/smoke-test.sh [<image:tag of the Core> <image:tag of the Backup>]    Without arguments it builds both.
# Needs Docker with Compose. deploy/backup-test.sh tests the Backup itself.
# The last line is "OK" or "ERROR: ...".
set -euo pipefail
cd "$(dirname "$0")/.."

run="core-smoke-$$"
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
admin_password="onlyForTheSmokeTestAdmin"
backup_password="onlyForTheSmokeTestBackup"
wrong_code="AAAA-AAAA-AAAA"
code_regex='[0-9A-Z]{4}-[0-9A-Z]{4}-[0-9A-Z]{4}'
fail2ban_base_image="alpine:3.23"
nginx_404="*<center>nginx</center>* 404" # the error page of nginx: the request did not reach the Core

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
CORE_DB_PASSWORD=onlyForTheSmokeTestCore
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
expect "home network from the configuration" "$(home_network "$home_ranges" | paste -sd ' ')" \
  "192.168.1.0/24 1; fd00:1234::/64 1;"
for invalid_range in 0.0.0.0/0 ::/0 "192.168.1.0/24;}" 192.168.1.20; do
  if home_network "$invalid_range" >/dev/null 2>&1; then fail "home-network.sh accepts $invalid_range"; fi
done
detected_ranges=$(home_network "") || fail "home-network.sh fails on this computer"
if grep -Evq '^([0-9A-Fa-f:.]+/[0-9]+ 1;)?$' <<< "$detected_ranges"; then fail "home-network.sh prints more than ranges"; fi

# deploy.sh reads the .env beside it: a copy of the script never sees a real .env.
cp deploy/deploy.sh deploy/home-network.sh "$work_directory/"
check_configuration() { CHECK_ONLY=1 "$work_directory/deploy.sh" || true; }
expect "deploy.sh with a valid .env" "$(check_configuration)" "*OK (only checked)"
sed -i 's/^CORE_DOMAIN=.*/CORE_DOMAIN=app.example.org;/' "$environment_file"
expect "deploy.sh with an invalid domain" "$(check_configuration)" "*ERROR: CORE_DOMAIN *"

# deploy.sh until the start of the stack, in a small repository of its own. The stand-in for sudo plays Docker: it knows
# only the image of the older commit and lets the start of Postgres fail.
(
  clone="$work_directory/clone"
  mkdir -p "$clone/deploy/nginx/generated" "$work_directory/bin"
  cp deploy/deploy.sh deploy/home-network.sh deploy/docker-compose.yml deploy/.env.example "$clone/deploy/"
  commit() { git -C "$clone" -c user.name=test -c user.email=test@example.org commit -q --allow-empty -m "$1"; }
  git -C "$clone" init -q && commit "with an image"
  published_version="sha-$(git -C "$clone" rev-parse HEAD | cut -c1-7)"
  commit "without an image"
  cat > "$work_directory/bin/sudo" <<STAND_IN
#!/usr/bin/env bash
case "\$*" in
  *"CORE_VERSION=$published_version "*" pull --quiet core core_backup") exit 0 ;;
  *" pull "*) echo "manifest unknown"; exit 1 ;;
  "docker ps "*) printf '%s\n' "database example/nginx-proxy-manager-db:1" "npm example/nginx-proxy-manager:2" ;;
  "docker inspect "*" npm") echo 192.0.2.7 ;;
  *) exit 1 ;;
esac
STAND_IN
  chmod +x "$work_directory/bin/sudo"
  deploy_environment="$clone/deploy/.env"
  run_deploy() { PATH="$work_directory/bin:$PATH" CLONE_IS_UPDATED=1 "$clone/deploy/deploy.sh" "$@" < /dev/null || true; }
  value_of() { sed -n "s/^$1=//p" "$deploy_environment"; }

  expect "deploy.sh without .env" "$(run_deploy)" "*.env created*ERROR: CORE_DOMAIN *"
  expect "found address of NPM" "$(value_of CORE_PROXY_ADDRESS)" 192.0.2.7
  expect "permissions of the new .env" "$(stat -c %a "$deploy_environment")" 600
  generated_password=$(value_of CORE_DB_ADMIN_PASSWORD)
  grep -Eqx '[0-9a-f]{64}' <<< "$generated_password" || fail "deploy.sh generates no admin password"

  # An old .env: a key is missing, and so is the line end of the last line.
  sed -i '/^CORE_DB_PASSWORD=/d; /^CORE_PROXY_ADDRESS=/d; s/^CORE_DOMAIN=$/CORE_DOMAIN=app.example.org/' "$deploy_environment"
  printf 'CORE_PROXY_ADDRESS=192.0.2.8' >> "$deploy_environment"
  output=$(run_deploy)
  expect "deploy.sh with another address of NPM" "$output" "*WARNING: *192.0.2.7*"
  expect "deploy.sh stops at the start of Postgres" "$output" "*ERROR: Postgres does not start*"
  expect "address of NPM in .env" "$(value_of CORE_PROXY_ADDRESS)" 192.0.2.8
  expect "newest version with an image" "$(value_of CORE_VERSION)" "$published_version"
  [ "$(value_of CORE_DB_ADMIN_PASSWORD)" = "$generated_password" ] || fail "deploy.sh replaces an existing password"
  grep -Eqx '[0-9a-f]{64}' <<< "$(value_of CORE_DB_PASSWORD)" || fail "deploy.sh does not add the missing password"

  grep -Eqx '[0-9a-f]{64}' <<< "$(value_of CORE_DB_BACKUP_PASSWORD)" || fail "deploy.sh generates no password for the Backup"

  echo "CORE_BACKUP_FOLDER=/mnt/disk" >> "$deploy_environment"
  expect "deploy.sh with a folder beside the disk" "$(run_deploy)" "*ERROR: CORE_BACKUP_FOLDER *"
  sed -i 's|^CORE_BACKUP_FOLDER=.*|CORE_BACKUP_FOLDER=/mnt/backup/disk/private-cloud|' "$deploy_environment"
  expect "deploy.sh without the disk" "$(run_deploy)" "*WARNING: no writable disk is mounted at /mnt/backup/disk*"
  expect "directory above the mount point" "$(value_of CORE_BACKUP_MOUNTS)" /mnt/backup

  expect "deploy.sh with an unknown version" "$(run_deploy sha-0000000)" "*ERROR: there is no Core image*"
  expect "version after a failed pull" "$(value_of CORE_VERSION)" "$published_version"
  chmod 644 "$deploy_environment" && sed -i 's/^CORE_DB_PASSWORD=.*/CORE_DB_PASSWORD=/' "$deploy_environment"
  expect "deploy.sh with a readable .env" "$(run_deploy)" "*ERROR: .env has permissions 644*"
  expect "no password in a readable .env" "$(value_of CORE_DB_PASSWORD)" ""
) || { echo "ERROR: deploy.sh does not prepare the start correctly (line above)"; exit 1; }

# --- Start ----------------------------------------------------------------------------------------------------------
if [ "$image" = "$built_image" ]; then
  docker build --quiet --tag "$image" core >/dev/null || fail "the image of the Core does not build"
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
container_id() { "${compose[@]}" ps -aq "$1"; }

site="http://core_nginx"
post_json=(-X POST -H "Content-Type: application/json" -d)
request() { # address of the client as NPM reports it, arguments of curl -> "<body> <status>"
  docker exec "$run-proxy" curl -s -m 10 --path-as-is -w ' %{http_code}' \
    -H "Host: $domain" -H "X-Real-IP: $1" "${@:2}"
}
count_statuses() { # like request, for a URL with a range such as [1-20] -> number of answers per status
  docker exec "$run-proxy" curl -s -m 10 --parallel -o /dev/null -w '%{http_code}\n' \
    -H "Host: $domain" -H "X-Real-IP: $1" "${@:2}" | sort | uniq -c
}

# deploy.sh, logrotate and the README call the containers by name; the test stack itself runs without fixed names.
for container in private-cloud-core private-cloud-db private-cloud-nginx private-cloud-backup; do
  grep -qx "    container_name: $container" deploy/docker-compose.yml || fail "no container is called $container"
done

# --- Status and containers ------------------------------------------------------------------------------------------
status=""
for _ in $(seq 20); do
  status=$(request "$outside_client" "$site/status") && break
  sleep 0.5
done
expect "status through nginx" "$status" '{"status":"ok","database":"reachable","setup":"open"} 200'

core_container=$(container_id core)
expect "health check of the Core" "$(docker inspect -f '{{.State.Health.Status}}' "$core_container")" healthy
expect "restrictions of the Core (user, read-only, capabilities, memory limit)" \
  "$(docker inspect -f '{{.Config.User}} {{.HostConfig.ReadonlyRootfs}} {{.HostConfig.CapDrop}} {{.HostConfig.Memory}}' \
    "$core_container")" "65532:65532 true ?ALL? 268435456"
expect "layers of the image (only the program)" "$(docker image inspect -f '{{len .RootFS.Layers}}' "$image")" 1
if docker exec "$core_container" /bin/sh -c true >/dev/null 2>&1; then fail "the image contains a shell"; fi
core_environment=$(docker inspect -f '{{json .Config.Env}}' "$core_container")
for forbidden in CORE_MIGRATION_DATABASE_URL "$admin_password"; do
  if grep -qF "$forbidden" <<< "$core_environment"; then fail "the environment of the Core contains $forbidden"; fi
done
backup_container=$(container_id core_backup)
expect "restrictions of the Backup (user, read-only, capabilities, memory limit)" \
  "$(docker inspect -f '{{.Config.User}} {{.HostConfig.ReadonlyRootfs}} {{.HostConfig.CapDrop}} {{.HostConfig.Memory}}' \
    "$backup_container")" "postgres true ?ALL? 536870912"
if grep -qF "$admin_password" <<< "$(docker inspect -f '{{json .Config.Env}}' "$backup_container")"; then
  fail "the environment of the Backup contains the admin password"
fi
if grep -qF "$backup_password" <<< "$core_environment"; then fail "the environment of the Core contains the access of the Backup"; fi
for _ in $(seq 20); do
  backup_log=$(docker logs "$backup_container" 2>&1)
  if grep -qF "the Backup service is running" <<< "$backup_log"; then break; fi
  sleep 0.5
done
expect "log of the Backup" "$backup_log" "*the Backup service is running*"
expect "services that start" "$("${compose[@]}" config --services | sort | paste -sd ' ')" \
  "core core_backup core_db core_migrate core_nginx core_role"
restore_output=$("${compose[@]}" run --rm -T core_restore <<< 1 2>&1) && fail "a restore without a disk succeeds"
expect "restore without a disk" "$restore_output" '*Restore from:*"error_kind":"disk_missing"*'
for service in core core_db core_nginx core_backup; do
  expect "published ports of $service" "$(docker port "$(container_id "$service")")" ""
done

# --- What nginx forwards --------------------------------------------------------------------------------------------
expect "hidden path" "$(request "$outside_client" "$site/.env")" "$nginx_404"
expect "method outside the API" "$(request "$outside_client" -X TRACE "$site/status")" "* 405"
expect "unknown path" "$(request "$outside_client" "$site/unknown")" '{"error":"unknown_operation"} 404'
if docker exec "$run-proxy" curl -s -m 10 "$site/status" >/dev/null; then fail "nginx answers a foreign host name"; fi
expect "asset links" \
  "$(request "$outside_client" "$site/.well-known/assetlinks.json" -w ' %{content_type} %{http_code}')" \
  '*"relation":?"delegate_permission/common.get_login_creds"?*"package_name":"com.mhc_works.privatecloud"*"'"$fingerprint"'"* application/json 200'

# --- Setup and recovery only from the home network ------------------------------------------------------------------
begin_setup() { # address of the client, code
  request "$1" "${post_json[@]}" "{\"name\":\"Smoke\",\"code\":\"$2\"}" "$site/setup/begin"
}
begin_recovery() { # address of the client
  request "$1" "${post_json[@]}" "{\"code\":\"$wrong_code\"}" "$site/recovery/begin"
}
rejected_code='{"error":"invalid_code"} 403'
expect "wrong Setup Code at home" "$(begin_setup "$home_client" "$wrong_code")" "$rejected_code"
expect "wrong Setup Code at home, IPv6" "$(begin_setup "$home_client_ipv6" "$wrong_code")" "$rejected_code"
expect "wrong Recovery Code at home" "$(begin_recovery "$home_client")" "$rejected_code"

if docker exec "$core_container" /core setup-code >/dev/null 2>&1; then fail "the running Core issues a Setup Code"; fi
issue_code() { "${compose[@]}" run --rm -T core_migrate "$@" 2>/dev/null; } # as the owner does on the Pi
setup_code_output=$(issue_code setup-code) || fail "setup-code fails"
setup_code=${setup_code_output%%$'\n'*}
[[ "$setup_code" =~ ^$code_regex$ ]] || fail "setup-code prints no code"
core_log=$(docker logs "$core_container" 2>&1)
if grep -qF "$setup_code" <<< "$core_log"; then fail "the Setup Code is in the log"; fi
database_log=$("${compose[@]}" logs core_db 2>&1)
grep -qF "issued a Setup Code or a Recovery Code" <<< "$database_log" || fail "the log does not record the issued code"
if grep -qF "$setup_code" <<< "$database_log"; then fail "the Setup Code is in the log of the database"; fi
begun_setup=$(begin_setup "$home_client" "$setup_code")
expect "valid Setup Code at home, status" "${begun_setup##* }" 200
expect "valid Setup Code from outside" "$(begin_setup "$outside_client" "$setup_code")" "$nginx_404"

# Other private networks and Docker addresses are not the home network.
for foreign_client in "$outside_client" 192.168.2.20 10.0.0.5 172.17.0.1 fd00:9999::1; do
  expect "Setup from $foreign_client" "$(begin_setup "$foreign_client" "$wrong_code")" "$nginx_404"
  expect "recovery from $foreign_client" "$(begin_recovery "$foreign_client")" "$nginx_404"
done
for area in setup recovery; do
  encoded_area=$(printf '%%%02x' "'$area")${area:1}
  for path in "/$area" "/$area/" "/$area/complete" "/$area/begin/" "/$area/begin?x=1" "/$area%2Fbegin" \
    "//$area/begin" "/$area//begin" "/%2F$area/begin" "/./$area/begin" "/status/../$area/begin" \
    "/status/%2e%2e/$area/begin" "/$encoded_area/begin" "/${area^^}/begin" "/${area^}/Begin"; do
    expect "$path from outside" "$(request "$outside_client" "${post_json[@]}" '{}' "$site$path")" "$nginx_404"
  done
  expect "absolute request target for $area from outside" \
    "$(request "$outside_client" "${post_json[@]}" '{}' --request-target "http://$domain/$area/begin" "$site")" "$nginx_404"
done
# Only NPM may name the client: from any other address the header does not count.
expect "Setup with an invented X-Real-IP" \
  "$("${compose[@]}" exec -T core_nginx curl -s -m 10 -w ' %{http_code}' -H "Host: $domain" -H "X-Real-IP: $home_client" \
    "${post_json[@]}" '{}' http://127.0.0.1/setup/begin)" "$nginx_404"

if unknown_user=$(issue_code recovery-code Nobody); then
  fail "recovery-code accepts an unknown User"
fi
expect "recovery-code for an unknown User" "$unknown_user" '*"error_kind":"unknown_user"*'
if [[ "$unknown_user" =~ $code_regex ]]; then fail "recovery-code prints a code for an unknown User"; fi

# --- Sign-in --------------------------------------------------------------------------------------------------------
expect "request without a Session" "$(request "$outside_client" "$site/me")" '{"error":"not_signed_in"} 401'
begun_sign_in=$(request "$outside_client" -X POST "$site/sign-in/begin")
expect "sign-in from outside, status" "${begun_sign_in##* }" 200
ceremony=$(sed -E 's/^\{"ceremony":"([^"]+)".*/\1/' <<< "$begun_sign_in")
expect "sign-in with an invented passkey" \
  "$(request "$outside_client" "${post_json[@]}" "{\"ceremony\":\"$ceremony\",\"answer\":\"{}\"}" "$site/sign-in/complete")" \
  '{"error":"sign_in_rejected"} 401'

# --- fail2ban -------------------------------------------------------------------------------------------------------
access_log=$("${compose[@]}" exec -T core_nginx cat /var/log/nginx/access.log)
printf '%s\n' "$access_log" > "$work_directory/access.log"
# The real fail2ban reads the log: it cuts the time out of a line before it applies the filter, unlike grep.
counted=$(docker run --rm -v "$PWD/deploy/fail2ban/filter.d-core-failed-attempts.conf:/filter.conf:ro" \
  -v "$work_directory/access.log:/access.log:ro" "$fail2ban_base_image" \
  sh -c 'apk add --quiet --no-cache fail2ban && fail2ban-regex --out msg /access.log /filter.conf') \
  || fail "fail2ban cannot read the access log"
expect_counted() { # address of the client, request and status
  grep -Eq "^$1 - - \[[^]]+\] $2 " <<< "$counted" || fail "fail2ban does not count $2 from $1"
}
expect_counted "$home_client" '"POST /setup/begin" 403'
expect_counted "$home_client_ipv6" '"POST /setup/begin" 403'
expect_counted "$home_client" '"POST /recovery/begin" 403'
expect_counted "$outside_client" '"GET /me" 401'
expect_counted "$outside_client" '"POST /sign-in/complete" 401'
if grep -Evq '" 40[13] ' <<< "$counted"; then fail "fail2ban counts more than 401 and 403"; fi
if grep -qF '?' <<< "$access_log"; then fail "the access log contains a query"; fi

# --- Too many requests ----------------------------------------------------------------------------------------------
# Every check has its own client, because nginx counts per address. 20 requests stay below the general limit.
expect "limit for the sign-in" "$(count_statuses 203.0.113.8 -X POST "$site/sign-in/begin?[1-20]")" "* 200*429"
expect "limit for codes" \
  "$(count_statuses 192.168.1.21 "${post_json[@]}" "{\"code\":\"$wrong_code\"}" "$site/recovery/begin?[1-20]")" "* 403*429"
expect "limit for all requests" "$(count_statuses 203.0.113.9 "$site/status?[1-100]")" "* 200*429"
expect "status for another client after that" "$(request "$outside_client" "$site/status")" '{"status":"ok",* 200'

echo "OK"
