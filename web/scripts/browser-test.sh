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
  server {
    listen 443 ssl;
    ssl_certificate /tls/certificate;
    ssl_certificate_key /tls/key;
    location / {
      proxy_pass http://core_nginx;
      proxy_set_header Host \$host;
      proxy_set_header X-Real-IP $home_client;
      proxy_set_header X-Forwarded-Proto https;
    }
  }
}
NGINX
docker cp --quiet "$certificate" "$run-proxy:/tls"
docker exec "$run-proxy" nginx -c /tls/nginx.conf || fail "the proxy does not start"

setup_code=$(issue_code setup-code) || fail "setup-code fails"
export SETUP_CODE="${setup_code%%$'\n'*}"
export ANDROID_FINGERPRINT="$fingerprint" DOMAIN="$domain"
PROXY_ADDRESS=$(sed -n 's/^CORE_PROXY_ADDRESS=//p' "$environment_file")
CERTIFICATE_KEY_HASH=$(openssl x509 -in "$certificate/certificate" -pubkey -noout | openssl pkey -pubin -outform der \
  | openssl dgst -sha256 -binary | base64)
export PROXY_ADDRESS CERTIFICATE_KEY_HASH
# A proxy of this computer does not know the domain of the test.
export no_proxy="$domain${no_proxy:+,$no_proxy}"
(cd web && npx playwright test) || fail "the test in the browser failed (see the lines above)"
echo "OK"
