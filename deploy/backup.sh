#!/usr/bin/env bash
# Writes one dated copy of everything the team server holds, into ~/tavio/backups/<date>_<time>/ :
#   database.dump   the whole database (pg_dump's own format; README.md says how to put it back)
#   media.tar.gz    the media folder (the small pictures)
#   settings.env    the settings file, with the master key that opens what the database holds sealed
# Run it as the machine's normal user:  bash ~/tavio/code/deploy/backup.sh
# setup.sh makes it run every night. The newest 7 copies are kept (KEEP=30 keeps 30). The folder holds secrets:
# it can be read by this user only.
set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
TAVIO_HOME="${TAVIO_HOME:-$(dirname "$(dirname "$HERE")")}"
KEEP="${KEEP:-7}"
case "$KEEP" in ''|*[!0-9]*|0) echo "KEEP must be a whole number above 0" >&2; exit 1 ;; esac

umask 077
out="$TAVIO_HOME/backups/$(date -u +%Y-%m-%d_%H%M%S)"
mkdir -p "$out"
cd "$HERE"

sudo docker compose exec -T db pg_dump -U takes -Fc takes </dev/null > "$out/database.dump"
sudo docker compose exec -T server tar -C /data -cf - media </dev/null | gzip > "$out/media.tar.gz"
cp "$TAVIO_HOME/.env" "$out/settings.env"
[ -s "$out/database.dump" ] || { echo "the database copy is empty: $out" >&2; exit 1; }

# the oldest dated folders beyond the newest $KEEP go
find "$TAVIO_HOME/backups" -mindepth 1 -maxdepth 1 -type d -name '20??-??-??_??????' | sort | head -n -"$KEEP" | xargs -r rm -rf

echo "backup written: $out ($(du -sh "$out" | cut -f1): the database, the media folder, the settings)"
