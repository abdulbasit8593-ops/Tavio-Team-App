#!/usr/bin/env bash
# Sets up the team server on a fresh Ubuntu machine (22.04 or 24.04; written for Amazon Lightsail), and brings it up
# to date when it is run again. Run it as the machine's normal user (ubuntu), not as root:
#
#     bash ~/tavio/code/deploy/setup.sh
#
# It asks nothing. What it does, in order: Docker, the machine's own firewall (ports 80 and 443), a 4 GB swap file on
# a machine with little memory, the settings file with two secrets it makes itself, the build, the start, a check that
# the server answers, the owner's first account, a check of the key guard, and a nightly backup.
# Running it again is safe: it keeps every secret and every account, and builds and starts what is new.
#
# The folders (TAVIO_HOME is the folder that holds the code folder, ~/tavio):
#   ~/tavio/code               this code, replaced at every update
#   ~/tavio/.env               the settings and secrets; made here, never replaced
#   ~/tavio/settings.env       optional: settings handed over for this run (names: .env.example); read, then deleted
#   ~/tavio/releases           the app's installers (docs/release.md)
#   ~/tavio/backups            dated copies (backup.sh)
#   ~/tavio/first-sign-in.txt  the owner's first sign-in
# No secret is ever printed, except the owner's first password, once, when a person runs this at a terminal.
set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
CODE="$(dirname "$HERE")"
TAVIO_HOME="${TAVIO_HOME:-$(dirname "$CODE")}"
ENV_FILE="$TAVIO_HOME/.env"
GIVEN="$TAVIO_HOME/settings.env"
SIGN_IN="$TAVIO_HOME/first-sign-in.txt"
NOTES=()

step() { printf '\n== %s\n' "$*"; }
stop() { printf '\nSTOPPED: %s\n' "$*" >&2; exit 1; }

[ "$(id -u)" -ne 0 ] || stop "Run this as the machine's normal user (ubuntu), not as root."
sudo -n true 2>/dev/null || stop "This user cannot use sudo without a password."
umask 077
mkdir -p "$TAVIO_HOME/releases" "$TAVIO_HOME/backups"
# the installers are read by the server's own user inside its container
chmod 755 "$TAVIO_HOME/releases"
me="$(id -un)"

# ---------- the settings file ----------

# get NAME [file]: the value of the last line "NAME=..." (empty when there is none)
get() {
  local file="${2:-$ENV_FILE}"
  [ -f "$file" ] || return 0
  sed -n "s/^$1=//p" "$file" | tail -n 1 | tr -d '\r'
}
# put NAME VALUE: replaces the line in .env, or adds it
put() {
  local tmp
  tmp="$(mktemp "$TAVIO_HOME/.env.XXXXXX")"
  if [ -f "$ENV_FILE" ]; then grep -v "^$1=" "$ENV_FILE" > "$tmp" || true; fi
  printf '%s=%s\n' "$1" "$2" >> "$tmp"
  mv "$tmp" "$ENV_FILE"
}
# a value Compose reads as it is written: no space, quote, $, # or backslash
plain() { case "$1" in *[[:space:]\"\'\$\#\\]*) return 1 ;; *) return 0 ;; esac; }

# ---------- 1. Docker ----------

step "Docker"
need=()
sudo docker compose version >/dev/null 2>&1 || need+=(docker.io docker-compose-v2)
sudo docker buildx version >/dev/null 2>&1 || need+=(docker-buildx)
command -v curl >/dev/null || need+=(curl)
command -v openssl >/dev/null || need+=(openssl)
if [ "${#need[@]}" -gt 0 ]; then
  # a fresh machine may still be updating itself: wait for its lock instead of failing
  sudo apt-get -o DPkg::Lock::Timeout=300 update -y
  sudo DEBIAN_FRONTEND=noninteractive apt-get -o DPkg::Lock::Timeout=300 install -y "${need[@]}"
fi
sudo systemctl enable --now docker >/dev/null 2>&1 || stop "Docker did not start."
# so that "docker" works without sudo at this user's next sign-in
sudo usermod -aG docker "$me"
sudo docker compose version
sudo docker buildx version >/dev/null 2>&1 || stop "Docker's builder (docker-buildx) could not be installed. The build needs it."

# ---------- 2. the machine's own firewall ----------

step "Firewall"
if command -v ufw >/dev/null && sudo ufw status 2>/dev/null | grep -q '^Status: active'; then
  sudo ufw allow 80/tcp >/dev/null
  sudo ufw allow 443/tcp >/dev/null
  echo "ports 80 and 443 are open in this machine's firewall (ufw)"
else
  echo "this machine's own firewall is off, so nothing to open here"
fi
echo "Amazon's firewall is separate: ports 80 and 443 must be open on the instance's Networking page in Lightsail."

# ---------- 3. swap ----------

step "Memory"
mem_mb="$(awk '/MemTotal/ {print int($2/1024)}' /proc/meminfo)"
if [ -n "$(swapon --show --noheadings 2>/dev/null)" ]; then
  echo "$mem_mb MB of memory, and a swap file is on already"
elif [ "$mem_mb" -ge 3800 ]; then
  echo "$mem_mb MB of memory: no swap file is needed"
else
  if [ ! -f /swapfile ]; then
    free_mb="$(df -Pm / | awk 'NR==2 {print $4}')"
    [ "$free_mb" -ge 9000 ] || stop "The disk has only $free_mb MB free. The swap file and the build need about 9000 MB."
    sudo fallocate -l 4G /swapfile 2>/dev/null || sudo dd if=/dev/zero of=/swapfile bs=1M count=4096 status=none
    sudo chmod 600 /swapfile
    sudo mkswap /swapfile >/dev/null
  fi
  sudo swapon /swapfile
  grep -q '^/swapfile ' /etc/fstab || echo '/swapfile none swap sw 0 0' | sudo tee -a /etc/fstab >/dev/null
  echo "$mem_mb MB of memory: a 4 GB swap file is on (the build needs it), and stays on after a restart"
fi
if [ "$mem_mb" -lt 1500 ]; then jobs=1; elif [ "$mem_mb" -lt 7000 ]; then jobs=2; else jobs="$(nproc)"; fi

# ---------- 4. the settings ----------

step "Settings"
[ -n "$(get POSTGRES_PASSWORD)" ] || put POSTGRES_PASSWORD "$(openssl rand -hex 24)"
[ -n "$(get TAKES_MASTER_KEY)" ] || put TAKES_MASTER_KEY "$(openssl rand -base64 32)"

owner_email="owner@example.com"
owner_name="Owner"
public_ip=""
if [ -f "$GIVEN" ]; then
  for name in TAKES_DOMAIN TAKES_GUARD_URL TAKES_GUARD_KEY TAKES_GOOGLE_SIGNIN_CLIENT_ID TAKES_GOOGLE_SIGNIN_CLIENT_SECRET \
              TAKES_BUDGET_TZ TAKES_CONTACT_EMAIL TAKES_DRIVE_UPLOAD_BEARER; do
    value="$(get "$name" "$GIVEN")"
    [ -n "$value" ] || continue
    plain "$value" || stop "The value given for $name has a space or a sign that cannot be in the settings file."
    put "$name" "$value"
  done
  value="$(get OWNER_EMAIL "$GIVEN")"; [ -z "$value" ] || owner_email="$value"
  value="$(get OWNER_NAME "$GIVEN")"; [ -z "$value" ] || owner_name="$value"
  public_ip="$(get PUBLIC_IP "$GIVEN")"
  rm -f "$GIVEN"
  echo "took the settings handed over for this run, and deleted that file"
fi
[ -n "$(get TAKES_GUARD_URL)" ] || put TAKES_GUARD_URL ""
[ -n "$(get TAKES_BUDGET_TZ)" ] || put TAKES_BUDGET_TZ "UTC"

# The server's name. TAKES_DOMAIN decides: a domain of one's own, or (empty) the free name made from this machine's
# public address. The address is the one handed over for this run. Without one, the free name of the last run stays;
# only when there is none yet is the machine asked for its own address.
is_ip() { [[ "$1" =~ ^[0-9]{1,3}(\.[0-9]{1,3}){3}$ ]]; }
amazon_ip() {
  local token
  token="$(curl -fsS -m 3 -X PUT -H 'X-aws-ec2-metadata-token-ttl-seconds: 60' http://169.254.169.254/latest/api/token 2>/dev/null)" || return 0
  curl -fsS -m 3 -H "X-aws-ec2-metadata-token: $token" http://169.254.169.254/latest/meta-data/public-ipv4 2>/dev/null || true
}
domain="$(get TAKES_DOMAIN)"
old_name="$(get SERVER_NAME)"
if [ -n "$domain" ]; then
  server_name="$domain"
elif is_ip "$public_ip"; then
  server_name="${public_ip//./-}.sslip.io"
elif [[ "$old_name" == *.sslip.io ]]; then
  server_name="$old_name"
else
  public_ip="$(amazon_ip)"
  is_ip "$public_ip" || public_ip="$(curl -fsS -m 5 https://checkip.amazonaws.com 2>/dev/null | tr -d '[:space:]' || true)"
  is_ip "$public_ip" || stop "This machine's public address could not be worked out. Write the server's name as TAKES_DOMAIN in $ENV_FILE and run this again."
  server_name="${public_ip//./-}.sslip.io"
fi
case "$server_name" in *[!A-Za-z0-9.-]*|"") stop "\"$server_name\" is not a server name. It is a name only, without https:// and without a path." ;; esac
if [ -n "$old_name" ] && [ "$old_name" != "$server_name" ]; then
  NOTES+=("The server's name changed from $old_name to $server_name. Every person signs out once and signs in with the new address, and the next installer must be built with it.")
fi
put SERVER_NAME "$server_name"
put TAKES_PUBLIC_URL "https://$server_name"
put TAVIO_RELEASES "$TAVIO_HOME/releases"
put BUILD_JOBS "$jobs"
chmod 600 "$ENV_FILE"
ln -sfn "$ENV_FILE" "$HERE/.env"
echo "the server's name: $server_name"
if [ -z "$(get TAKES_GUARD_URL)" ] || [ -z "$(get TAKES_GUARD_KEY)" ]; then
  NOTES+=("The key guard is not fully configured (TAKES_GUARD_URL and TAKES_GUARD_KEY): the server runs, but hands out no work, so nobody can make anything.")
fi
if [ -z "$(get TAKES_GOOGLE_SIGNIN_CLIENT_ID)" ] || [ -z "$(get TAKES_GOOGLE_SIGNIN_CLIENT_SECRET)" ]; then
  NOTES+=("No Google client is set: the app shows no \"Continue with Google\", and the company's Google Drive cannot be connected.")
fi

# ---------- 5. build and start ----------

cd "$HERE"
step "Building the server (the first time 20 to 40 minutes on a small machine; a few minutes after that)"
sudo env BUILDKIT_PROGRESS=plain docker compose build server
step "Starting"
sudo docker compose up -d --remove-orphans
# Caddy holds the Caddyfile of the code folder it was started from. After an update with another Caddyfile it is
# started afresh, so that it reads the new one (its certificate is kept in its own volume).
if ! sudo docker compose exec -T caddy cat /etc/caddy/Caddyfile </dev/null 2>/dev/null | cmp -s - "$HERE/Caddyfile"; then
  sudo docker compose up -d --force-recreate --no-deps caddy
fi

# ---------- 6. does it answer ----------

step "Checks"
answers=""
for _ in $(seq 1 60); do
  if curl -fsS -m 3 http://127.0.0.1:8787/v1/health >/dev/null 2>&1; then answers=yes; break; fi
  sleep 2
done
if [ -z "$answers" ]; then
  sudo docker compose ps || true
  sudo docker compose logs --tail 30 server || true
  stop "The server did not answer within two minutes. Its last lines are above."
fi
echo "the server answers on this machine"

# from outside, with its certificate (Caddy asks for one at its first start; that takes up to a minute)
https=""
for _ in $(seq 1 45); do
  if curl -fsS -m 5 "https://$server_name/v1/health" >/dev/null 2>&1; then https=yes; break; fi
  sleep 4
done
if [ -n "$https" ]; then
  echo "https://$server_name answers, with a certificate"
else
  sudo docker compose logs --tail 15 caddy 2>&1 | sed 's/^/  /' || true
  NOTES+=("https://$server_name does not answer yet. Most often: ports 80 and 443 are not open on the instance's Networking page in Lightsail, or (with your own domain) its DNS record does not point at this machine yet. Fix that and run this script again.")
fi

# ---------- 7. the owner's first account ----------

people="$(sudo docker compose exec -T db psql -U takes -d takes -X -A -t -c 'SELECT count(*) FROM users' </dev/null 2>/dev/null | tr -d '[:space:]' || true)"
case "$people" in
  0)
    password="$(openssl rand -hex 10 | sed 's/.\{5\}/&-/g; s/-$//')"
    # written before the account is made: the password is never lost between the two
    printf '%s\n' "The first sign-in of the team server. Keep this file to yourself." "Server address: https://$server_name" "" \
      "Owner" "  Email: $owner_email" "  Password: $password" "" \
      "Change the password in the app: Settings > Your account > Change the password." > "$SIGN_IN"
    chmod 600 "$SIGN_IN"
    printf '%s\n' "$password" | sudo docker compose exec -T server takes-server admin create --email "$owner_email" --name "$owner_name" \
      || stop "The owner's account could not be made. The line above says why."
    if [ -t 1 ]; then
      printf '\nThe owner signs in with (shown this once; it is also in %s):\n  Email: %s\n  Password: %s\n' "$SIGN_IN" "$owner_email" "$password"
    else
      echo "the owner's first sign-in is in $SIGN_IN (not shown here)"
    fi
    unset password
    ;;
  ''|*[!0-9]*) stop "The database did not say how many accounts it has." ;;
  *) echo "accounts in the database: $people (none was made or changed)" ;;
esac

# ---------- 8. the key guard ----------

if [ -n "$(get TAKES_GUARD_KEY)" ]; then
  if guard="$(sudo docker compose exec -T server takes-server guard check </dev/null 2>&1)"; then
    echo "key guard: $(printf '%s\n' "$guard" | tail -n 1)"
  else
    NOTES+=("The key guard check failed: $(printf '%s\n' "$guard" | tail -n 1)")
  fi
fi

# ---------- 9. a backup every night ----------

printf '%s\n' "# Tavio Generator: a dated copy of the database, the media folder and the settings, every night at 21:15 UTC" \
  "15 21 * * * $me bash $HERE/backup.sh >> $TAVIO_HOME/backups/backup.log 2>&1" | sudo tee /etc/cron.d/tavio-backup >/dev/null
sudo chmod 644 /etc/cron.d/tavio-backup
echo "a backup is written every night into $TAVIO_HOME/backups (the newest 7 are kept)"

# ---------- done ----------

printf '\nThe team server is running: https://%s\n' "$server_name"
if [ "${#NOTES[@]}" -gt 0 ]; then
  printf '\nNEEDS ATTENTION:\n'
  for note in "${NOTES[@]}"; do printf -- '- %s\n' "$note"; done
  exit 2
fi
