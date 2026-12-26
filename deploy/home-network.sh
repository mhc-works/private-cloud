#!/usr/bin/env bash
# Prints the home network of this computer as lines for `geo $home_network` (nginx/templates/00-limits.conf.template).
# Setup and recovery are reachable only from these addresses. deploy.sh writes the output to
# nginx/generated/home-network.geo on every run.
#
# The ranges are those on the interface with the default route: the IPv4 network of the router and the IPv6 prefixes
# that it announces, also the public one, because devices in the Wi-Fi have it. Docker networks are on other
# interfaces, so they never count. CORE_HOME_NETWORK (ranges separated by commas) replaces them, for example for a VPN.
# Without a result the output is empty, and Setup and recovery stay closed.
# Usage: deploy/home-network.sh    Output: one line "<range> 1;" per range. Error: message on stderr, status 1.
set -euo pipefail

ranges() {
  if [ -n "${CORE_HOME_NETWORK:-}" ]; then
    printf '%s\n' "$CORE_HOME_NETWORK" | tr -s ', ' '\n'
    return
  fi
  command -v ip >/dev/null 2>&1 || return 0
  { ip -4 route show default; ip -6 route show default; } 2>/dev/null \
    | awk '{ for (i = 1; i < NF; i++) if ($i == "dev") print $(i + 1) }' | sort -u \
    | while read -r interface; do
        ip -4 route show dev "$interface" scope link 2>/dev/null || true
        ip -6 route show dev "$interface" 2>/dev/null || true
      done \
    | awk '$1 ~ /\// && !/ via / && $1 !~ /^(fe80:|ff|169\.254\.)/ { print $1 }'
}

ranges | sort -u | while read -r range; do
  [ -n "$range" ] || continue
  # The line becomes nginx configuration: accept only a range in CIDR notation, and never "all addresses".
  if ! printf '%s' "$range" | grep -Eq '^(([0-9]{1,3}\.){3}[0-9]{1,3}/[0-9]{1,2}|[0-9A-Fa-f:]*:[0-9A-Fa-f:]*/[0-9]{1,3})$' \
     || [ "$((10#${range##*/}))" -eq 0 ]; then
    echo "not a valid range for the home network: $range (expected for example 192.168.1.0/24 or fd00:1234::/64)" >&2
    exit 1
  fi
  echo "$range 1;"
done
