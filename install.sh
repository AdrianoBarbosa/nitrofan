#!/bin/sh
# Instala ou remove o serviço (nitrofand). Precisa de root.
# Uso: pkexec "$PWD/install.sh" [--uninstall]
# O app não é copiado: ele roda do AppImage ou de target/release.
set -eu
cd "$(dirname "$0")"

UNIT=/etc/systemd/system/nitrofand.service
# Cria /run/nitrofan no boot, mesmo com o serviço desligado, para a tecla N.
TMPFILES=/etc/tmpfiles.d/nitrofan.conf

# Até a 0.1.3 o app era instalado no sistema e tinha um ícone na bandeja.
remove_old_app() {
    pkill -f '^(/usr/local/bin/)?nitrofan --tray' || true
    rm -f /usr/local/bin/nitrofan \
        /usr/local/share/applications/nitrofan.desktop \
        /usr/local/share/icons/hicolor/scalable/apps/nitrofan.svg \
        /etc/xdg/autostart/nitrofan-tray.desktop
}

case "${1:-}" in
--uninstall)
    systemctl disable --now nitrofand.service || true
    remove_old_app
    rm -f /usr/local/bin/nitrofand "$UNIT" "$TMPFILES"
    rm -rf /run/nitrofan
    systemctl daemon-reload
    ;;
"")
    install -Dm755 target/release/nitrofand /usr/local/bin/nitrofand
    install -Dm644 dist/nitrofand.service "$UNIT"
    mkdir -p "${TMPFILES%/*}"
    echo 'd /run/nitrofan 0750 root wheel -' >"$TMPFILES"
    systemd-tmpfiles --create "$TMPFILES"
    remove_old_app
    systemctl daemon-reload
    systemctl enable nitrofand.service
    systemctl restart nitrofand.service
    ;;
*)
    echo "Erro: opção desconhecida: $1" >&2
    exit 1
    ;;
esac
