#!/usr/bin/env bash
# Search host user profiles before system browsers, keeping sandbox writes private.
DATA_HOME="${HOST_XDG_DATA_HOME:-${HOME}/.local/share}"
export XDG_DATA_DIRS="${DATA_HOME}:${XDG_DATA_DIRS:-/usr/local/share:/usr/share}:/run/host/usr/share:/var/lib/flatpak/exports/share:/var/lib/snapd/desktop:${DATA_HOME}/flatpak/exports/share"
exec /app/bin/switchyard-bin "$@"
