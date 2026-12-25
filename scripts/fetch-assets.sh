#!/bin/sh
# Download fonts and sprites, and with --reference also the images of both
# versions of MacTR for the visual tests. Usage: scripts/fetch-assets.sh [--reference] [DIRECTORY]
set -eu
cd "$(dirname "$0")/.."

reference=
if [ "${1:-}" = --reference ]; then
    reference=1
    shift
fi
dest=${1:-assets}
mkdir -p "$dest"

original=https://raw.githubusercontent.com/beret21/MacTR/fa71116
mactr=https://raw.githubusercontent.com/m1ng-li/mac-thermalright-ai-monitor/18679ed2997b731c5651294eb7b8a52cccc8b3ff
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

have() { # FILE SHA256
    echo "$2  $1" | sha256sum --check >/dev/null 2>&1
}

install_checked() { # FILE NAME SHA256
    have "$1" "$3" || { echo "$2: unexpected checksum" >&2; exit 1; }
    install -Dm644 "$1" "$dest/$2"
    echo "$2"
}

download() { # URL NAME SHA256
    have "$dest/$2" "$3" && return
    curl -fsSL --retry 3 -o "$work/file" "$1"
    install_checked "$work/file" "$2" "$3"
}

sprite() { # SWIFT_FILE NAME SHA256
    have "$dest/$2" "$3" && return
    curl -fsSL --retry 3 -o "$work/swift" "$mactr/Sources/MacTR/Rendering/$1"
    # MacTR embeds its sprites as base64 string literals
    grep -oE '^ *"[A-Za-z0-9+/=]+"' "$work/swift" | tr -d ' "\n' | base64 -d > "$work/file"
    install_checked "$work/file" "$2" "$3"
}

inter=4989b125924991b90d05b2d16e0e388c48f7d5bb8b30539bbf9c755278d0ccaf
if ! have "$dest/InterVariable.ttf" $inter; then
    curl -fsSL --retry 3 -o "$work/inter.zip" https://github.com/rsms/inter/releases/download/v4.1/Inter-4.1.zip
    python3 -m zipfile -e "$work/inter.zip" "$work/inter"
    install_checked "$work/inter/InterVariable.ttf" InterVariable.ttf $inter
fi
download https://github.com/notofonts/noto-cjk/raw/Sans2.004/Sans/Variable/OTF/NotoSansCJKsc-VF.otf \
    NotoSansCJKsc-VF.otf 2745e9681cb9d8a5c8901b62c9e1bd98c9c774365fc3b84dd467621013b51cd3
sprite PikachuAsset.swift pikachu.png 29a6ad9559d1c914af8774ebf21ff1868aea3e958d37cf363aa968297a79dbde
sprite BongoCatAsset.swift bongocat.png 20f059838fa160048c9cca632c83493df03a703dbe2d3f6a4b0fc4881d3a9fe7

if [ -n "$reference" ]; then
    download "$original/img/monitor-final.png" reference/monitor.png \
        72457f745b0c953bd6e7a122c7c3588ae54fdf92fd4d8a483b085a07148bded3
    download "$mactr/img/dashboard-demo.png" reference/dashboard-demo.png \
        9f500610b050f73178f179aac36bf5be8e3aeec28819b7ef2c68ff327904899a
    download "$mactr/img/dashboard.gif" reference/dashboard.gif \
        f1d954bee82668565060b0a0988fe35a8fc4d9a060813bf7db3ddadc276165c0
fi
