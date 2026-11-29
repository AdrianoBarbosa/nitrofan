#!/bin/sh
# Uso: cargo build --release && pkexec "$PWD/install.sh" [--uninstall]
set -eu
cd "$(dirname "$0")"

if [ "${1:-}" = "--uninstall" ]; then
    systemctl disable --now nitrofand.service || true
    pkill -f '^(/usr/local/bin/)?nitrofan --tray' || true
    rm -f /usr/local/bin/nitrofan /usr/local/bin/nitrofand \
        /etc/systemd/system/nitrofand.service \
        /usr/local/share/applications/nitrofan.desktop \
        /usr/local/share/icons/hicolor/scalable/apps/nitrofan.svg \
        /etc/xdg/autostart/nitrofan-tray.desktop
    systemctl daemon-reload
    exit 0
fi

install -Dm755 target/release/nitrofand /usr/local/bin/nitrofand
install -Dm755 target/release/nitrofan /usr/local/bin/nitrofan
install -Dm644 dist/nitrofand.service /etc/systemd/system/nitrofand.service
install -Dm644 dist/nitrofan.desktop /usr/local/share/applications/nitrofan.desktop
install -Dm644 dist/nitrofan.svg /usr/local/share/icons/hicolor/scalable/apps/nitrofan.svg
install -Dm644 dist/nitrofan-tray.desktop /etc/xdg/autostart/nitrofan-tray.desktop
systemctl daemon-reload
systemctl enable nitrofand.service
systemctl restart nitrofand.service
