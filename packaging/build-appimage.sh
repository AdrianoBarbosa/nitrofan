#!/bin/sh
# Gera o AppImage em target/appimage/. Requer Docker e curl.
# Compila num Debian 12 para rodar em distros com glibc 2.36 ou mais nova.
set -eu
cd "$(dirname "$0")/.."
VERSION=$(sed -n 's/^version = "\(.*\)"/\1/p' gui/Cargo.toml)
OUT=$PWD/target/appimage
APPDIR=$OUT/NitroFan.AppDir
PAYLOAD=$APPDIR/usr/share/nitrofan
mkdir -p "$OUT/cargo" "$OUT/build"

docker run --rm --user "$(id -u):$(id -g)" \
    -v "$PWD:/src:ro" -v "$OUT:/out" -w /src \
    -e CARGO_HOME=/out/cargo -e CARGO_TARGET_DIR=/out/build \
    rust:1-bookworm cargo build --release --locked

TOOL=${APPIMAGETOOL:-$OUT/appimagetool}
if [ ! -x "$TOOL" ]; then
    curl -fsSL -o "$TOOL" \
        https://github.com/AppImage/appimagetool/releases/download/continuous/appimagetool-x86_64.AppImage
    chmod +x "$TOOL"
fi

rm -rf "$APPDIR"
install -Dm755 packaging/AppRun "$APPDIR/AppRun"
install -Dm755 install.sh "$PAYLOAD/install.sh"
install -Dm755 install-driver.sh "$PAYLOAD/install-driver.sh"
install -Dm755 "$OUT/build/release/nitrofan" "$PAYLOAD/target/release/nitrofan"
install -Dm755 "$OUT/build/release/nitrofand" "$PAYLOAD/target/release/nitrofand"
install -Dm644 dist/nitrofand.service "$PAYLOAD/dist/nitrofand.service"
# O atalho que o AppImage precisa ter; o do menu é escrito pelo próprio app.
install -Dm644 packaging/nitrofan.desktop "$APPDIR/nitrofan.desktop"
install -Dm644 dist/nitrofan.svg "$APPDIR/nitrofan.svg"
ln -s nitrofan.svg "$APPDIR/.DirIcon"

IMAGE=NitroFan-$VERSION-x86_64.AppImage
ARCH=x86_64 "$TOOL" --appimage-extract-and-run "$APPDIR" "$OUT/$IMAGE"
(cd "$OUT" && sha256sum "$IMAGE" >"$IMAGE.sha256")
echo "$OUT/$IMAGE"
