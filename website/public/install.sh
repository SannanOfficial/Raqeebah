#!/bin/sh
#
# Installs the Raqeebah CLI.
#
#   curl -fsSL https://raqeebah.syedsannan.com/install.sh | sh
#
# Prefer not to pipe a script from the internet into a shell? That instinct is
# right, and this tool's audience has it. Download it, read it, then run it:
#
#   curl -fsSL https://raqeebah.syedsannan.com/install.sh -o install.sh
#   less install.sh && sh install.sh
#
# Or skip it entirely and take a binary from the releases page, which publishes
# a SHA256SUMS file to check it against.
#
# Environment:
#   RAQEEBAH_VERSION       version to install (default: the latest release)
#   RAQEEBAH_INSTALL_DIR   where to put the binary (default: ~/.local/bin)
#   RAQEEBAH_ALLOW_ROOT    set to 1 to permit running as root

set -eu

REPO="SannanOfficial/Raqeebah"
INSTALL_DIR="${RAQEEBAH_INSTALL_DIR:-$HOME/.local/bin}"

say() { printf '%s\n' "$*"; }
die() { printf 'install.sh: %s\n' "$*" >&2; exit 1; }

need() {
    command -v "$1" >/dev/null 2>&1 || die "this needs $1, which is not on PATH."
}

# Installing as root would put a file owned by root into a location the CLI
# later writes config beside. Nothing here needs the privilege, so nothing here
# asks for it — and it never calls sudo on someone's behalf.
if [ "$(id -u)" = "0" ] && [ "${RAQEEBAH_ALLOW_ROOT:-0}" != "1" ]; then
    die "refusing to run as root. Re-run as your own user, or set RAQEEBAH_ALLOW_ROOT=1."
fi

need uname
need mktemp
need tar

if command -v curl >/dev/null 2>&1; then
    fetch() { curl -fsSL "$1" -o "$2"; }
    fetch_stdout() { curl -fsSL "$1"; }
elif command -v wget >/dev/null 2>&1; then
    fetch() { wget -qO "$2" "$1"; }
    fetch_stdout() { wget -qO- "$1"; }
else
    die "this needs curl or wget, and found neither."
fi

# A checksum that is skipped is not a checksum. If neither tool is present this
# stops rather than installing an unverified binary with a warning nobody reads.
if command -v sha256sum >/dev/null 2>&1; then
    checksum() { sha256sum "$1" | cut -d' ' -f1; }
elif command -v shasum >/dev/null 2>&1; then
    checksum() { shasum -a 256 "$1" | cut -d' ' -f1; }
else
    die "this needs sha256sum or shasum to verify the download, and found neither."
fi

os="$(uname -s)"
arch="$(uname -m)"

case "$os" in
    Linux)  os_part="unknown-linux-musl" ;;
    Darwin) os_part="apple-darwin" ;;
    *)
        die "no prebuilt binary for $os. Windows binaries and the source build are at
        https://github.com/$REPO/releases"
        ;;
esac

case "$arch" in
    x86_64|amd64)  arch_part="x86_64" ;;
    aarch64|arm64) arch_part="aarch64" ;;
    *)
        die "no prebuilt binary for $arch. Build from source:
        cargo build --release -p raqeebah"
        ;;
esac

target="${arch_part}-${os_part}"

version="${RAQEEBAH_VERSION:-}"
if [ -z "$version" ]; then
    say "Finding the latest release…"
    version="$(
        fetch_stdout "https://api.github.com/repos/$REPO/releases/latest" |
            sed -n 's/.*"tag_name" *: *"\([^"]*\)".*/\1/p' |
            head -n 1
    )"
    [ -n "$version" ] || die "could not determine the latest version. Set RAQEEBAH_VERSION to pick one."
fi

version_number="${version#v}"
archive="raqeebah-${version_number}-${target}.tar.gz"
base="https://github.com/$REPO/releases/download/${version}"

tmp="$(mktemp -d)"
# Runs on any exit, including a failed download, so a partial archive is never
# left behind.
trap 'rm -rf "$tmp"' EXIT INT TERM

say "Downloading raqeebah ${version} for ${target}…"
fetch "${base}/${archive}" "${tmp}/${archive}" ||
    die "could not download ${base}/${archive}
        Check that ${version} has a build for ${target}:
        https://github.com/$REPO/releases"

fetch "${base}/SHA256SUMS" "${tmp}/SHA256SUMS" ||
    die "could not download the checksums for ${version}. Refusing to install unverified."

expected="$(sed -n "s|^\([0-9a-f]\{64\}\)  *\.\{0,1\}/\{0,1\}${archive}\$|\1|p" "${tmp}/SHA256SUMS" | head -n 1)"
[ -n "$expected" ] || die "SHA256SUMS has no entry for ${archive}. Refusing to install unverified."

actual="$(checksum "${tmp}/${archive}")"
if [ "$actual" != "$expected" ]; then
    die "checksum mismatch for ${archive}.
        expected ${expected}
        got      ${actual}
        Nothing was installed."
fi
say "Checksum verified."

tar -xzf "${tmp}/${archive}" -C "$tmp"

# The layout is fixed by the release workflow: one directory named after the
# archive, holding the binary. Looked up directly rather than searched for, so
# a surprising archive fails here instead of installing whatever it did find.
binary="${tmp}/raqeebah-${version_number}-${target}/raqeebah"
[ -f "$binary" ] || die "the archive did not contain raqeebah where expected."

mkdir -p "$INSTALL_DIR"
# Installed via a temporary name and moved, so an install over a running binary
# replaces it rather than writing into it.
cp "$binary" "${INSTALL_DIR}/raqeebah.new"
chmod 755 "${INSTALL_DIR}/raqeebah.new"
mv "${INSTALL_DIR}/raqeebah.new" "${INSTALL_DIR}/raqeebah"

say ""
say "Installed raqeebah ${version} to ${INSTALL_DIR}/raqeebah"

case ":${PATH}:" in
    *":${INSTALL_DIR}:"*) ;;
    *)
        say ""
        say "${INSTALL_DIR} is not on your PATH. Add it:"
        say ""
        say "    export PATH=\"${INSTALL_DIR}:\$PATH\""
        ;;
esac

say ""
say "Next:"
say ""
say "    raqeebah init server https://your-raqeebah-server:3000"
say ""
say "Then register a service in the dashboard — it shows the exact"
say "'raqeebah init service' command to run here."
