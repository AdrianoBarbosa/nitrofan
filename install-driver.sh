#!/bin/sh
# Instala, troca ou remove o módulo de kernel via DKMS.
# Uso: ./install-driver.sh [--driver linuwu|sense] [--check | --uninstall | --force]
#   linuwu  acer-wmi-linuwu (padrão)
#   sense   Linuwu-Sense
# Rode como usuário comum; a senha de administrador é pedida quando preciso.
set -eu

KERNEL=$(uname -r)

die() {
    echo "Erro: $*" >&2
    exit 1
}

# Versões testadas com o NitroFan. É código de kernel: não siga o branch.
select_driver() {
    case $1 in
    linuwu)
        REPO=https://github.com/adityaruplaha/acer-wmi-linuwu
        COMMIT=e7227e0e84b3c043f522b1bea8e5c5af31e66bba
        NAME=acer-wmi-linuwu
        VERSION=7.3.0.1
        ;;
    sense)
        REPO=https://github.com/0x7375646F/Linuwu-Sense
        COMMIT=4483b6c38b9bb963ac9ada9ca476578e0c63cc08
        NAME=linuwu-sense
        VERSION=1.0
        ;;
    *) die "driver desconhecido: $1 (use linuwu ou sense)" ;;
    esac
    DRIVER=$1
}

# Modelos em que o acer-wmi-linuwu expõe o controle das FANs (lista do README).
# No Linuwu-Sense, a lista é conferida no próprio código baixado.
supported() {
    case $1 in
    "Nitro AN515-46" | "Nitro AN515-57" | "Nitro AN515-58" | "Nitro ANV15-51") return 0 ;;
    "Predator PH16-72" | "Predator PHN16-72" | "Predator PT14-51") return 0 ;;
    *) return 1 ;;
    esac
}

has_fans() {
    ls /sys/devices/platform/acer-wmi/hwmon/*/pwm1_enable >/dev/null 2>&1 ||
        ls /sys/devices/platform/acer-wmi/*_sense/fan_speed >/dev/null 2>&1
}

# Cada versão registrada no DKMS tem um atalho `source`.
installed() {
    ls -d /var/lib/dkms/"$1"/*/source >/dev/null 2>&1
}

# Pacotes que faltam, com os nomes da distro.
missing_packages() {
    if command -v pacman >/dev/null; then
        headers=$(cat "/usr/lib/modules/$KERNEL/pkgbase" 2>/dev/null || echo linux)-headers
    elif command -v apt-get >/dev/null; then
        headers=linux-headers-$KERNEL
    elif command -v dnf >/dev/null; then
        headers=kernel-devel-$KERNEL
    else
        headers=linux-headers
    fi
    for tool in dkms git make gcc; do
        command -v "$tool" >/dev/null || printf '%s ' "$tool"
    done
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

# Trechos que rodam como root, dentro do pkexec. O sh não tem variáveis locais,
# por isso as das funções começam com `_`.
ROOT_FUNCTIONS='
has_fans() {
    ls /sys/devices/platform/acer-wmi/hwmon/*/pwm1_enable >/dev/null 2>&1 ||
        ls /sys/devices/platform/acer-wmi/*_sense/fan_speed >/dev/null 2>&1
}
remove_dkms() {
    for _link in /var/lib/dkms/"$1"/*/source; do
        [ -L "$_link" ] || continue
        _entry=$(dirname "$_link")
        _version=$(basename "$_entry")
        # Sem o código em /usr/src o dkms se recusa a remover a entrada.
        if [ ! -d "$_link" ]; then
            rm -rf "$_entry"
            continue
        fi
        dkms remove "$1/$_version" --all || return 1
        rm -rf "/usr/src/$1-$_version"
    done
}
remove_linuwu() {
    remove_dkms acer-wmi-linuwu
}
remove_sense() {
    systemctl disable --now linuwu_sense.service 2>/dev/null || true
    modprobe -r linuwu_sense 2>/dev/null || true
    remove_dkms linuwu-sense || return 1
    rm -f /etc/modprobe.d/blacklist-acer_wmi.conf /etc/modules-load.d/linuwu_sense.conf \
        /etc/tmpfiles.d/linuwu_sense.conf /etc/systemd/system/linuwu_sense.service \
        "/lib/modules/$(uname -r)/kernel/drivers/platform/x86/linuwu_sense.ko"
    systemctl daemon-reload
    depmod -a
}
# Carrega o módulo pedido no lugar do que estiver em uso.
load() {
    modprobe -r linuwu_sense 2>/dev/null || true
    modprobe -r acer_wmi 2>/dev/null || true
    modprobe "$1"
}
works() {
    load "$1" || return 1
    sleep 2
    has_fans
}
# O DKMS remove de todos os kernels, então instala nos outros também.
other_kernels() {
    for _build in /lib/modules/*/build; do
        [ -e "$_build/Makefile" ] || continue
        _kernel=$(basename "$(dirname "$_build")")
        [ "$_kernel" != "$2" ] || continue
        dkms install "$1" -k "$_kernel" --force ||
            echo "Aviso: não compilou para o kernel $_kernel."
    done
}
# Para o serviço, lembrando se deve voltar depois.
stop_service() {
    was_active=
    ! systemctl is-active --quiet nitrofand.service || was_active=1
    systemctl stop nitrofand.service 2>/dev/null || true
}
restart_service() {
    if [ -n "$was_active" ] || systemctl is-enabled --quiet nitrofand.service 2>/dev/null; then
        systemctl reset-failed nitrofand.service 2>/dev/null || true
        systemctl restart nitrofand.service || true
    fi
}
'

# Roda dentro do pkexec. O driver anterior só sai depois de o novo funcionar.
ROOT_INSTALL='
set -e
driver=$1 source=$2 name=$3 version=$4 kernel=$5
stop_service
trap restart_service EXIT
remove_dkms "$name"
rm -rf "/usr/src/$name-$version"
dkms add "$source"
dkms build "$name/$version" -k "$kernel"
dkms install "$name/$version" -k "$kernel" --force
if [ "$driver" = sense ]; then
    if ! works linuwu_sense; then
        echo "O módulo novo não funcionou; voltando ao anterior."
        remove_sense
        load acer_wmi
        exit 1
    fi
    echo "blacklist acer_wmi" >/etc/modprobe.d/blacklist-acer_wmi.conf
    echo linuwu_sense >/etc/modules-load.d/linuwu_sense.conf
    remove_linuwu
else
    if ! works acer_wmi; then
        echo "O módulo novo não funcionou; voltando ao anterior."
        remove_linuwu
        if [ -d /var/lib/dkms/linuwu-sense ] && load linuwu_sense; then :; else load acer_wmi; fi
        exit 1
    fi
    remove_sense
fi
other_kernels "$name/$version" "$kernel"
'

[ "$(id -u)" -ne 0 ] || die "rode sem sudo, como usuário comum"

MODEL=$(cat /sys/class/dmi/id/product_name 2>/dev/null || echo desconhecido)
action=install
force=
select_driver linuwu
while [ $# -gt 0 ]; do
    case $1 in
    --driver)
        [ $# -gt 1 ] || die "--driver pede linuwu ou sense"
        select_driver "$2"
        shift
        ;;
    --force) force=1 ;;
    --check) action=check ;;
    --uninstall) action=uninstall ;;
    *) die "opção desconhecida: $1" ;;
    esac
    shift
done

case $action in
check)
    echo "Modelo: $MODEL"
    echo "Kernel: $KERNEL"
    echo "Pacotes faltando: $(missing_packages)"
    for name in acer-wmi-linuwu linuwu-sense; do
        echo "$name: $(installed $name && echo instalado || echo 'não instalado')"
    done
    echo "Controle das FANs: $(has_fans && echo disponível || echo indisponível)"
    exit 0
    ;;
uninstall)
    pkexec sh -c "$ROOT_FUNCTIONS"'
        set -e
        systemctl stop nitrofand.service 2>/dev/null || true
        remove_linuwu
        remove_sense
        load acer_wmi
    '
    echo "Driver original do kernel restaurado. Sem outro driver, o NitroFan não controla as FANs."
    exit 0
    ;;
esac

[ "$DRIVER" != linuwu ] || supported "$MODEL" || [ -n "$force" ] ||
    die "o modelo '$MODEL' não está na lista do $NAME (use --force por sua conta e risco)"
major=${KERNEL%%.*}
minor=${KERNEL#*.}
minor=${minor%%[!0-9]*}
[ "$major" -gt 6 ] || { [ "$major" -eq 6 ] && [ "$minor" -ge 14 ]; } ||
    die "o NitroFan precisa do kernel 6.14 ou mais novo (atual: $KERNEL)"
if command -v mokutil >/dev/null && mokutil --sb-state 2>/dev/null | grep -qi enabled; then
    echo "Aviso: com Secure Boot ligado, a chave do DKMS precisa estar registrada."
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
[ "$DRIVER" != sense ] || grep -qF "\"$MODEL\"" "$work/src/src/linuwu_sense.c" || [ -n "$force" ] ||
    die "o modelo '$MODEL' não aparece no código do $NAME (use --force por sua conta e risco)"

# Teste sem root e sem tocar no sistema: se não compilar, nada muda.
echo "Testando a compilação"
cp -r "$work/src" "$work/trial"
if [ "$DRIVER" = sense ]; then
    make -s -C "/lib/modules/$KERNEL/build" M="$work/trial" modules
else
    make -s -C "/lib/modules/$KERNEL/build" M="$work/trial/src" VERSION="$VERSION" modules
fi || die "o $NAME não compila no kernel $KERNEL; nada foi alterado"

echo "Instalando"
pkexec sh -c "$ROOT_FUNCTIONS$ROOT_INSTALL" sh "$DRIVER" "$work/src" "$NAME" "$VERSION" "$KERNEL" ||
    die "a instalação não foi concluída"

echo "Pronto: $NAME instalado e controle das FANs disponível."
