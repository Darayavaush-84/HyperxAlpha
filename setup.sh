#!/usr/bin/env bash
# Install the current HyperX Alpha release from GitHub as a regular user.
set -euo pipefail
export PATH=/usr/bin:/bin
releases=https://github.com/Darayavaush-84/HyperxAlpha/releases

fail() { printf 'HyperX Alpha: %s\n' "$*" >&2; exit 1; }

download() {
    curl -q --proto '=https' --proto-redir '=https' --connect-timeout 15 --max-time 180 \
        -fsSL --max-filesize "$3" -o "$2" "$1"
}

main() {
    local mode=${1:-} cmd sum name extra file= digest tag version current metadata
    [[ $# -le 1 ]] || fail 'Usage: setup.sh [--check]'
    case $mode in
        --help|-h) printf 'Usage: setup.sh [--check]\n  --check  Download and verify without installing.\n'; return ;;
        --check|'') ;;
        *) fail 'Usage: setup.sh [--check]' ;;
    esac
    (( EUID != 0 )) || fail 'Run as a regular user, without sudo.'
    [[ $(uname -sm) == 'Linux x86_64' ]] && grep -Eq '^ID="?(arch|cachyos)"?$' /etc/os-release ||
        fail 'Automatic installation requires Arch Linux or CachyOS on x86_64.'
    for cmd in curl sha256sum pacman vercmp mktemp; do
        command -v "$cmd" >/dev/null || fail "Missing command: $cmd"
    done
    work=$(mktemp -d /tmp/hyperx-alpha.XXXXXXXXXX)
    trap 'rm -rf -- "$work"' EXIT
    cd "$work"

    # Resolve latest once. Use the exact tag from the package name for the download.
    download "$releases/latest/download/SHA256SUMS" SHA256SUMS 65536
    while read -r sum name extra || [[ -n $sum ]]; do
        [[ $name == hyperx-alpha-*-x86_64.pkg.tar.zst ]] || continue
        [[ -z $file && -z $extra && $sum =~ ^[0-9a-f]{64}$ ]] ||
            fail 'Invalid or ambiguous package checksum.'
        [[ $name =~ ^hyperx-alpha-([0-9]+\.[0-9]+\.[0-9]+)-([1-9][0-9]*)-x86_64\.pkg\.tar\.zst$ ]] ||
            fail 'Unexpected package filename.'
        tag=${BASH_REMATCH[1]}
        version=$tag-${BASH_REMATCH[2]}
        file=$name
        digest=$sum
    done < SHA256SUMS
    [[ -n $file ]] || fail 'No HyperX Alpha x86_64 package in SHA256SUMS.'
    printf 'HyperX Alpha %s\n' "$version"

    if current=$(pacman -Q hyperx-alpha 2>/dev/null); then
        current=${current#hyperx-alpha }
        printf 'Installed version: %s\n' "$current"
        case $(vercmp "$version" "$current") in
            1) ;;
            0)
                if [[ $mode != --check ]]; then
                    echo 'Already up to date.'
                    return
                fi
                ;;
            -1) fail 'A newer version is installed. Skipping downgrade.' ;;
            *) fail 'Cannot compare versions.' ;;
        esac
    fi

    printf 'Downloading %s\n' "$file"
    download "$releases/download/$tag/$file" "$file" 67108864
    printf '%s  %s\n' "$digest" "$file" | sha256sum --strict --check -
    # Inspect just the archive here. Pacman resolves dependencies during installation.
    metadata=$(pacman -Up --nodeps --nodeps --print-format '%n %v %a' "./$file")
    [[ $metadata == "hyperx-alpha $version x86_64" ]] || fail 'Unexpected package metadata.'
    if [[ $mode == --check ]]; then
        echo 'Package verified. No changes made.'
        return
    fi

    for cmd in sudo pgrep; do
        command -v "$cmd" >/dev/null || fail "Missing command: $cmd"
    done
    # Redirect only the prompts. Bash still needs to reach EOF on the script pipe.
    install_package "$work/$file" </dev/tty
    [[ $(pacman -Q hyperx-alpha) == "hyperx-alpha $version" ]] || fail 'Installation not completed.'
    echo 'Open HyperX Alpha from the application menu or run hyperx-alpha.'
}

install_package() {
    while true; do
        if pgrep -x hyperx-alpha >/dev/null; then
            read -r -p 'Choose Quit in the HyperX Alpha tray menu, then press Enter to continue or Ctrl+C to cancel. ' || exit 1
        elif [[ $? == 1 ]]; then
            break
        else
            fail 'Cannot check for a running instance.'
        fi
    done
    sudo pacman -U --needed "$1"
}

# Bash must receive the closing brace before it can run the installer.
{
    main "$@"
}
