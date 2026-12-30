#!/usr/bin/env bash
# Build a local Arch package, with no installation or update checks.
set -euo pipefail
cd "$(dirname "$0")/.."
version=$(awk -F '"' '/^version = /{print $2; exit}' Cargo.toml)
[[ $version =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]]
name="hyperx-alpha-$version"
release=$(awk -F= '/^pkgrel=/{print $2; exit}' packaging/PKGBUILD.in)
[[ $release =~ ^[0-9]+$ ]]
out="$PWD/dist/$version-$release"
mkdir -p "$out" target
work=$(mktemp -d "$PWD/target/package.XXXXXXXX")
trap 'rm -rf -- "$work"' EXIT
tar --sort=name --owner=0 --group=0 --numeric-owner --mtime="@${SOURCE_DATE_EPOCH:-0}" \
    --transform "s,^,$name/," -czf "$work/$name.tar.gz" \
    .gitignore Cargo.toml Cargo.lock build.rs tauri.conf.json README.md NOTICE \
    locales/*.json locales/README.md \
    src/*.rs src/desktop/*.rs src/audio_engine/*.rs ui/*.{html,css,js,svg} ui/fonts/*.{txt,ttf} assets/icon.png \
    tests/*.rs tests/*.cjs tests/*.py tests/data/*.txt packaging/{*.in,*.cjs,*.sh,*.rules}
digest=$(sha256sum "$work/$name.tar.gz" | cut -d' ' -f1)
sed "s/@VERSION@/$version/g;s/@SHA256@/$digest/g" packaging/PKGBUILD.in > "$work/PKGBUILD"
cd "$work"
export PACKAGER='HyperX Alpha <local@localhost.invalid>'
export PKGDEST=$work BUILDDIR=$work SRCDEST=$work PKGEXT='.pkg.tar.zst'
makepkg --clean --noconfirm
package="$name-$release-x86_64.pkg.tar.zst"
pacman -Qp "$package"
sha256sum "$name.tar.gz" PKGBUILD "$package" > SHA256SUMS
install -m644 "$package" "$name.tar.gz" PKGBUILD SHA256SUMS "$out/"
echo "$out/$package"
