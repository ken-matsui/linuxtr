#!/bin/sh
# Build and install for the current user, and start at boot. Only the udev rule
# needs root; its command is printed at the end unless it is already in place.
set -eu
cd "$(dirname "$0")/.."

cargo build --release --locked
scripts/fetch-assets.sh "$HOME/.local/share/linuxtr"
install -Dm755 target/release/linuxtr "$HOME/.local/bin/linuxtr"
for unit in linuxtr.service linuxtr-usage.service linuxtr-usage.timer; do
    install -Dm644 packaging/$unit "$HOME/.config/systemd/user/$unit"
done
if [ -e /sys/devices/cpu_atom/cpus ]; then
    # Leave the performance cores of a hybrid CPU to real work
    for unit in linuxtr linuxtr-usage; do
        dropin="$HOME/.config/systemd/user/$unit.service.d/efficiency-cores.conf"
        mkdir -p "$(dirname "$dropin")"
        printf '[Service]\nCPUAffinity=%s\n' "$(cat /sys/devices/cpu_atom/cpus)" > "$dropin"
    done
fi
[ -e "$HOME/.config/linuxtr/config.toml" ] ||
    install -Dm644 config.example.toml "$HOME/.config/linuxtr/config.toml"

rule=/etc/udev/rules.d/60-linuxtr.rules
sed "s/@USER@/$(id -un)/" packaging/60-linuxtr.rules.in > target/60-linuxtr.rules
if ! cmp -s target/60-linuxtr.rules $rule; then
    echo "The panel needs a udev rule. Install it once with:"
    echo "  sudo install -m644 $PWD/target/60-linuxtr.rules $rule &&" \
        "sudo udevadm control --reload && sudo udevadm trigger --subsystem-match=usb --attr-match=idVendor=0416"
fi

# Start user services at boot, without a login
loginctl enable-linger
systemctl --user daemon-reload
systemctl --user enable linuxtr.service linuxtr-usage.timer
systemctl --user restart linuxtr.service linuxtr-usage.timer
