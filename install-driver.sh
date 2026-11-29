#!/bin/sh
# Instala o módulo de kernel acer-wmi-linuwu via DKMS.
# Uso: ./install-driver.sh [--check | --uninstall | --force]
# Rode como usuário comum; a senha de administrador é pedida quando preciso.
set -eu

REPO=https://github.com/adityaruplaha/acer-wmi-linuwu
# Versão testada com o NitroFan. É código de kernel: não siga o branch.
COMMIT=e7227e0e84b3c043f522b1bea8e5c5af31e66bba
NAME=acer-wmi-linuwu
VERSION=7.3.0.1
KERNEL=$(uname -r)

die() {
    echo "Erro: $*" >&2
    exit 1
}

# Modelos em que o módulo expõe o controle das FANs (mesma lista do README).
supported() {
    case $1 in
    "Nitro AN515-46" | "Nitro AN515-57" | "Nitro AN515-58" | "Nitro ANV15-51") return 0 ;;
    "Predator PH16-72" | "Predator PHN16-72" | "Predator PT14-51") return 0 ;;
    *) return 1 ;;
    esac
}

has_pwm() {
    ls /sys/devices/platform/acer-wmi/hwmon/*/pwm1_enable >/dev/null 2>&1
}

installed() {
    command -v dkms >/dev/null && dkms status 2>/dev/null | grep -q "^$NAME[/,].*installed"
}

# Pacotes que faltam, com os nomes da distro.
missing_packages() {
    if command -v pacman >/dev/null; then
        headers=$(cat "/usr/lib/modules/$KERNEL/pkgbase" 2>/dev/null || echo linux)-headers
        make=make gcc=gcc
    elif command -v apt-get >/dev/null; then
        headers=linux-headers-$KERNEL
        make=make gcc=gcc
    elif command -v dnf >/dev/null; then
        headers=kernel-devel-$KERNEL
        make=make gcc=gcc
    else
        headers=linux-headers
        make=make gcc=gcc
    fi
    command -v dkms >/dev/null || printf 'dkms '
    command -v git >/dev/null || printf 'git '
    command -v make >/dev/null || printf '%s ' "$make"
    command -v gcc >/dev/null || printf '%s ' "$gcc"
    [ -e "/lib/modules/$KERNEL/build/Makefile" ] || printf '%s ' "$headers"
}

install_packages() {
    if command -v pacman >/dev/null; then
        pkexec pacman -S --needed --noconfirm "$@"
    elif command -v apt-get >/dev/null; then
        pkexec apt-get install -y "$@"
    elif command -v dnf >/dev/null; then
        pkexec dnf install -y "$@"
    else
        die "instale manualmente: $*"
    fi
}

[ "$(id -u)" -ne 0 ] || die "rode sem sudo, como usuário comum"

MODEL=$(cat /sys/class/dmi/id/product_name 2>/dev/null || echo desconhecido)
force=
case "${1:-}" in
"") ;;
--force) force=1 ;;
--check)
    echo "Modelo: $MODEL ($(supported "$MODEL" && echo suportado || echo 'não listado'))"
    echo "Kernel: $KERNEL"
    echo "Pacotes faltando: $(missing_packages)"
    echo "Módulo via DKMS: $(installed && echo instalado || echo 'não instalado')"
    echo "Controle das FANs: $(has_pwm && echo disponível || echo indisponível)"
    exit 0
    ;;
--uninstall)
    pkexec sh -c '
        systemctl stop nitrofand.service 2>/dev/null
        dkms remove "$1" --all || exit 1
        modprobe -r acer_wmi && modprobe acer_wmi
    ' sh "$NAME/$VERSION"
    echo "Driver original do kernel restaurado."
    exit 0
    ;;
*) die "opção desconhecida: $1" ;;
esac

if installed; then
    has_pwm || die "o módulo já está instalado, mas as FANs não aparecem. Reinicie o computador."
    echo "O módulo já está instalado e o controle das FANs está disponível."
    exit 0
fi
supported "$MODEL" || [ -n "$force" ] ||
    die "o modelo '$MODEL' não está na lista de suportados (use --force por sua conta e risco)"
major=${KERNEL%%.*}
minor=${KERNEL#*.}
minor=${minor%%[!0-9]*}
[ "$major" -gt 6 ] || { [ "$major" -eq 6 ] && [ "$minor" -ge 14 ]; } ||
    die "o módulo precisa do kernel 6.14 ou mais novo (atual: $KERNEL)"
[ ! -e /etc/modprobe.d/blacklist-acer_wmi.conf ] && [ ! -d /sys/module/linuwu_sense ] ||
    die "o Linuwu-Sense está instalado e entra em conflito. Remova antes: $REPO#migrating-from-linuwu-sense"
if command -v mokutil >/dev/null && mokutil --sb-state 2>/dev/null | grep -qi enabled; then
    echo "Aviso: com Secure Boot ligado, a chave do DKMS precisa estar registrada: $REPO#secure-boot"
fi

packages=$(missing_packages)
if [ -n "$packages" ]; then
    echo "Instalando dependências: $packages"
    # shellcheck disable=SC2086
    install_packages $packages
fi

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
echo "Baixando $NAME ($COMMIT)"
git -c advice.detachedHead=false clone -q "$REPO" "$work/src"
git -c advice.detachedHead=false -C "$work/src" checkout -q "$COMMIT"
[ "$(git -C "$work/src" rev-parse HEAD)" = "$COMMIT" ] || die "o código baixado não é o esperado"

echo "Compilando e instalando"
pkexec sh -c '
    set -e
    # Sobra de uma tentativa anterior.
    dkms remove "$2" --all >/dev/null 2>&1 || true
    rm -rf "/usr/src/$3"
    dkms add "$1"
    dkms install "$2" -k "$4"
    modprobe -r acer_wmi
    modprobe acer_wmi
    systemctl try-restart nitrofand.service 2>/dev/null || true
' sh "$work/src" "$NAME/$VERSION" "$NAME-$VERSION" "$KERNEL"

has_pwm || die "módulo instalado, mas o controle das FANs não apareceu. Veja: journalctl -k | grep acer"
echo "Pronto: o controle das FANs está disponível."
