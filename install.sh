#!/bin/sh
# Installs Doll on macOS and Linux:
#
#   curl -fsSL https://raw.githubusercontent.com/eniac-caine/Doll/main/install.sh | sh
#
# It downloads the `doll` command for this computer from the newest GitHub release,
# checks it against its published SHA-256 checksum, puts it in ~/.doll/bin and adds that
# folder to PATH. Nothing else on the computer changes, and nothing needs root.
#
# Settings, all optional:
#   DOLL_VERSION=0.6.0        install this version instead of the newest
#   DOLL_INSTALL=/some/dir    install into /some/dir/bin instead of ~/.doll/bin
#   DOLL_NO_MODIFY_PATH=1     don't touch shell start-up files
#   DOLL_NO_VSCODE=1          don't add the Doll extension to VS Code
#   DOLL_TARGET, DOLL_DOWNLOAD_BASE   pick the build and where it comes from (for testing)
#   DOLL_VSCODE_BASE          where the VS Code extension comes from (for testing)

set -eu

REPO="eniac-caine/Doll"

say() { printf '%s\n' "$*"; }
fail() {
    printf 'doll install: %s\n' "$*" >&2
    exit 1
}

need() {
    command -v "$1" >/dev/null 2>&1 || fail "this needs \`$1\`, which isn't installed."
}

# ----- which build -----

target() {
    if [ -n "${DOLL_TARGET:-}" ]; then
        printf '%s' "$DOLL_TARGET"
        return
    fi
    os=$(uname -s)
    arch=$(uname -m)
    case "$arch" in
        x86_64 | amd64) arch=x86_64 ;;
        arm64 | aarch64) arch=aarch64 ;;
        *) fail "there is no Doll for $arch processors yet." ;;
    esac
    case "$os" in
        Linux) printf '%s' "$arch-unknown-linux-gnu" ;;
        Darwin)
            # A terminal running under Rosetta reports x86_64 on Apple silicon.
            if [ "$arch" = x86_64 ] && [ "$(sysctl -n hw.optional.arm64 2>/dev/null || echo 0)" = 1 ]; then
                arch=aarch64
            fi
            printf '%s' "$arch-apple-darwin"
            ;;
        MINGW* | MSYS* | CYGWIN*)
            fail "on Windows, install from PowerShell: irm https://raw.githubusercontent.com/$REPO/main/install.ps1 | iex"
            ;;
        *) fail "there is no Doll for $os yet." ;;
    esac
}

download() {
    # download URL FILE
    if command -v curl >/dev/null 2>&1; then
        curl --proto '=https,file' --tlsv1.2 -fsSL "$1" -o "$2"
    elif command -v wget >/dev/null 2>&1; then
        wget -q "$1" -O "$2"
    else
        fail "this needs \`curl\` or \`wget\` to download Doll."
    fi
}

sha256() {
    if command -v sha256sum >/dev/null 2>&1; then
        sha256sum "$1" | cut -d ' ' -f 1
    elif command -v shasum >/dev/null 2>&1; then
        shasum -a 256 "$1" | cut -d ' ' -f 1
    else
        fail "this needs \`sha256sum\` or \`shasum\` to check the download."
    fi
}

# ----- PATH -----

add_to_path() {
    # add_to_path FILE LINE: adds LINE to FILE once.
    file=$1
    line=$2
    if [ -f "$file" ] && grep -F "$line" "$file" >/dev/null 2>&1; then
        return
    fi
    mkdir -p "$(dirname "$file")"
    printf '\n# Doll\n%s\n' "$line" >>"$file"
    say "  added doll to your PATH in $file"
}

setup_path() {
    bin=$1
    case ":$PATH:" in
        *":$bin:"*) on_path=1 ;;
        *) on_path=0 ;;
    esac
    if [ "${DOLL_NO_MODIFY_PATH:-0}" = 1 ]; then
        return
    fi
    export_line="export PATH=\"$bin:\$PATH\""
    shell_name=$(basename "${SHELL:-sh}")
    for f in "$HOME/.profile" "$HOME/.bashrc" "$HOME/.bash_profile" "$HOME/.zshrc"; do
        [ -f "$f" ] && add_to_path "$f" "$export_line"
    done
    # A shell's start-up file may not exist yet.
    case "$shell_name" in
        zsh) add_to_path "$HOME/.zshrc" "$export_line" ;;
        bash) [ -f "$HOME/.bashrc" ] || add_to_path "$HOME/.bashrc" "$export_line" ;;
        fish) add_to_path "$HOME/.config/fish/config.fish" "fish_add_path \"$bin\"" ;;
        *) [ -f "$HOME/.profile" ] || add_to_path "$HOME/.profile" "$export_line" ;;
    esac
}

# ----- VS Code -----

add_vscode() {
    # add_vscode BASE: adds the Doll extension to VS Code, if VS Code is here. The
    # extension has its own releases; BASE is where the newest one is.
    [ "${DOLL_NO_VSCODE:-0}" = 1 ] && return 0
    command -v code >/dev/null 2>&1 || return 0
    vsix="$tmp/doll-vscode.vsix"
    if download "$1/doll-vscode.vsix" "$vsix" 2>/dev/null &&
        download "$1/doll-vscode.vsix.sha256" "$vsix.sha256" 2>/dev/null &&
        [ "$(cut -d ' ' -f 1 <"$vsix.sha256")" = "$(sha256 "$vsix")" ] &&
        code --install-extension "$vsix" --force >/dev/null 2>&1; then
        say "  added the Doll extension to VS Code"
    else
        say "  couldn't add the VS Code extension this time (doll works fine without it)"
    fi
}

# ----- install -----

main() {
    need uname
    need tar
    need mkdir
    t=$(target)
    home=${DOLL_INSTALL:-"$HOME/.doll"}
    bin="$home/bin"
    asset="doll-$t.tar.gz"
    if [ -n "${DOLL_DOWNLOAD_BASE:-}" ]; then
        base=$DOLL_DOWNLOAD_BASE
    elif [ -n "${DOLL_VERSION:-}" ]; then
        base="https://github.com/$REPO/releases/download/v${DOLL_VERSION#v}"
    else
        base="https://github.com/$REPO/releases/latest/download"
    fi

    say ""
    say "  installing doll for $t ..."
    tmp=$(mktemp -d 2>/dev/null || mktemp -d -t doll)
    trap 'rm -rf "$tmp"' EXIT INT TERM

    download "$base/$asset" "$tmp/$asset" ||
        fail "couldn't download $base/$asset. Check your connection, or see https://github.com/$REPO/releases."
    download "$base/$asset.sha256" "$tmp/$asset.sha256" ||
        fail "couldn't download the checksum for $asset."
    expected=$(cut -d ' ' -f 1 <"$tmp/$asset.sha256")
    actual=$(sha256 "$tmp/$asset")
    [ "$expected" = "$actual" ] ||
        fail "the download doesn't match its checksum, so it wasn't installed. Please try again."
    say "  checksum checks out (sha-256 $actual)"

    tar -xzf "$tmp/$asset" -C "$tmp"
    [ -f "$tmp/doll" ] || fail "the download doesn't contain \`doll\`."
    mkdir -p "$bin"
    chmod +x "$tmp/doll"
    # Replace any older doll in one step.
    mv -f "$tmp/doll" "$bin/doll.new"
    mv -f "$bin/doll.new" "$bin/doll"
    say "  installed $bin/doll"

    setup_path "$bin"
    add_vscode "${DOLL_VSCODE_BASE:-https://github.com/$REPO/releases/download/vscode-latest}"

    "$bin/doll" welcome

    if [ "$on_path" = 0 ]; then
        say "  one more thing: this terminal can't see doll yet. run this once"
        say "  (new terminals already can):"
        say ""
        say "    export PATH=\"$bin:\$PATH\""
        say ""
    fi
}

main "$@"
