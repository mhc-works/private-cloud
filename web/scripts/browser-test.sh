#!/usr/bin/env bash
# Tests the Web App in Chromium against the whole stack: Core, Postgres and nginx in containers. The container that plays
# the Nginx Proxy Manager also ends TLS here, because browsers allow passkeys only over https.
# Usage: web/scripts/browser-test.sh [<image:tag of the Core> <image:tag of the Backup>]    Without arguments it builds both.
# Needs Linux (the browser reaches the container directly), Docker with Compose, openssl and in web/: npm ci, npx playwright
# install chromium. The last line is "OK" or "ERROR: ...".
set -euo pipefail
cd "$(dirname "$0")/../.."

run="web-browser-$$"
# shellcheck source=deploy/test-stack.sh
source deploy/test-stack.sh "$@"
start_stack

certificate="$work_directory/certificate"
mkdir "$certificate"
openssl req -x509 -newkey ec -pkeyopt ec_paramgen_curve:prime256v1 -nodes -days 1 -subj "/CN=$domain" \
  -addext "subjectAltName=DNS:$domain" -keyout "$certificate/key" -out "$certificate/certificate" 2>/dev/null
cat > "$certificate/nginx.conf" <<NGINX
events {}
http {
  access_log off;
  # The test names another client to be outside the home network.
  map \$http_x_test_client \$client { default \$http_x_test_client; "" $home_client; }
  server {
    listen 443 ssl;
    ssl_certificate /tls/certificate;
    ssl_certificate_key /tls/key;
    proxy_set_header Host \$host;
    proxy_set_header X-Real-IP \$client;
    proxy_set_header X-Forwarded-Proto https;
    location / {
      proxy_pass http://core_nginx;
    }
    # The files of a newer Web App, as soon as the test puts them there.
    location ~ ^/app/(index.html|ngsw.json)\$ {
      root /new-version;
      try_files \$uri @core;
    }
    location @core {
      proxy_pass http://core_nginx;
    }
  }
}
NGINX
docker cp --quiet "$certificate" "$run-proxy:/tls"
docker exec "$run-proxy" nginx -c /tls/nginx.conf || fail "the proxy does not start"

setup_code=$(issue_code setup-code) || fail "setup-code fails"
export SETUP_CODE="${setup_code%%$'\n'*}"
# The tests issue the Recovery Codes as the Admin does on the Pi.
export ISSUE_CODE="$work_directory/issue-code"
printf '#!/usr/bin/env bash\ncd %q && exec %s run --rm -T core_migrate "$@" 2>/dev/null\n' "$PWD" "${compose[*]@Q}" > "$ISSUE_CODE"
chmod +x "$ISSUE_CODE"
# The test installs a newer Web App, given as a folder with the files that differ.
export PUBLISH="$work_directory/publish"
printf '#!/usr/bin/env bash\nchmod -R a+rX "$1" && docker cp --quiet "$1" %q\n' "$run-proxy:/new-version" > "$PUBLISH"
chmod +x "$PUBLISH"
export OUTSIDE_CLIENT="$outside_client"
export ANDROID_FINGERPRINT="$fingerprint" DOMAIN="$domain"
PROXY_ADDRESS=$(sed -n 's/^CORE_PROXY_ADDRESS=//p' "$environment_file")
CERTIFICATE_KEY_HASH=$(openssl x509 -in "$certificate/certificate" -pubkey -noout | openssl pkey -pubin -outform der \
  | openssl dgst -sha256 -binary | base64)
export PROXY_ADDRESS CERTIFICATE_KEY_HASH
# A proxy of this computer does not know the domain of the test.
export no_proxy="$domain${no_proxy:+,$no_proxy}"
(cd web && npx playwright test) || fail "the test in the browser failed (see the lines above)"
echo "OK"
