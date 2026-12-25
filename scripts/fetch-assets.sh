#!/bin/sh
# Download the font, and with --reference also the image of MacTR for the visual
# tests. Usage: scripts/fetch-assets.sh [--reference] [DIRECTORY]
set -eu
cd "$(dirname "$0")/.."

reference=
if [ "${1:-}" = --reference ]; then
    reference=1
    shift
fi
dest=${1:-assets}
mkdir -p "$dest"

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

have() { # NAME SHA256
    echo "$2  $dest/$1" | sha256sum --check >/dev/null 2>&1
}

install_checked() { # FILE NAME SHA256
    echo "$3  $1" | sha256sum --check >/dev/null 2>&1 || { echo "$2: unexpected checksum" >&2; exit 1; }
    install -Dm644 "$1" "$dest/$2"
    echo "$2"
}

inter=4989b125924991b90d05b2d16e0e388c48f7d5bb8b30539bbf9c755278d0ccaf
if ! have InterVariable.ttf $inter; then
    curl -fsSL --retry 3 -o "$work/inter.zip" https://github.com/rsms/inter/releases/download/v4.1/Inter-4.1.zip
    python3 -m zipfile -e "$work/inter.zip" "$work/inter"
    install_checked "$work/inter/InterVariable.ttf" InterVariable.ttf $inter
fi

monitor=72457f745b0c953bd6e7a122c7c3588ae54fdf92fd4d8a483b085a07148bded3
if [ -n "$reference" ] && ! have reference/monitor.png $monitor; then
    curl -fsSL --retry 3 -o "$work/monitor.png" \
        https://raw.githubusercontent.com/beret21/MacTR/fa711164ae7acb23e21803006c615794402326ab/img/monitor-final.png
    install_checked "$work/monitor.png" reference/monitor.png $monitor
fi
