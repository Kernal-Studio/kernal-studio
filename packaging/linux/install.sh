#!/bin/sh
# Installs (or uninstalls) Kernal Studio: program, .desktop launcher, icon, file
# types and AppStream metadata, in the freedesktop locations. Same as
# packaging/linux/install.sh in Wasabi and Cracotte.
#
#   packaging/linux/install.sh                    # into ~/.local (no sudo)
#   sudo packaging/linux/install.sh               # into /usr/local
#   packaging/linux/install.sh --prefix /opt/kernal-studio
#   packaging/linux/install.sh --uninstall        # removes these files, and only them
#   packaging/linux/install.sh --docs ../docs/dist
#
# Documentation packs (*.ksdoc, built in the docs repository, github.com/Kernal-Studio/docs)
# are installed in <prefix>/share/kernal-studio/doc. By default they are
# taken from ../docs/dist next to this repository, if it exists.
# The packs the user generated or imported (~/.config/kernal-studio/doc) are
# never touched.
#
# DESTDIR (environment variable) is honored, for package builders.
#
# The configuration (c64.toml) is looked up in $XDG_CONFIG_HOME/kernal-studio/
# (~/.config/kernal-studio/ by default). On a per-user install, if it is not there
# yet, the repository's c64.toml is copied there. Uninstalling keeps it.
set -eu

usage() {
    cat <<'USAGE'
Usage: install.sh [--prefix DIR] [--no-build] [--docs DIR] [--uninstall]

  --prefix DIR      installation location
                    (default: ~/.local, or /usr/local as root)
  --no-build        do not build: use the existing target/release/c64-ide
  --docs DIR        folder of documentation packs (*.ksdoc) to install
                    (default: ../docs/dist if it exists)
  --uninstall       remove the files installed by this script
USAGE
}

root_dir=$(CDPATH= cd -- "$(dirname -- "$0")/../.." && pwd)
packaging_dir="$root_dir/packaging/linux"

if [ "$(id -u)" -eq 0 ]; then
    prefix=/usr/local
    # Building as root would leave root-owned files in target/.
    build=no
else
    prefix="$HOME/.local"
    build=yes
fi
action=install
docs_src="$root_dir/../docs/dist"

while [ $# -gt 0 ]; do
    case "$1" in
        --prefix)
            [ $# -ge 2 ] || { usage >&2; exit 2; }
            prefix=$2
            shift 2
            ;;
        --prefix=*)
            prefix=${1#--prefix=}
            shift
            ;;
        --no-build) build=no; shift ;;
        --docs)
            [ $# -ge 2 ] || { usage >&2; exit 2; }
            docs_src=$2
            shift 2
            ;;
        --docs=*)
            docs_src=${1#--docs=}
            shift
            ;;
        --uninstall) action=uninstall; shift ;;
        -h | --help) usage; exit 0 ;;
        *) usage >&2; exit 2 ;;
    esac
done

case "$prefix" in
    /*) ;;
    *) echo "The prefix must be an absolute path: $prefix" >&2; exit 2 ;;
esac
# These characters would need escaping in the .desktop file and in sed
# (`%` starts a field code in Exec=).
case "$prefix" in
    *[\"\`\$\\\|\&%]*)
        echo "Unsupported character in the prefix: $prefix" >&2
        exit 2
        ;;
esac

destdir=${DESTDIR:-}
bin_file="$prefix/bin/kernal-studio"
data_dir="$prefix/share"
desktop_file="$data_dir/applications/kernal-studio.desktop"
icon_file="$data_dir/icons/hicolor/scalable/apps/kernal-studio.svg"
metainfo_file="$data_dir/metainfo/kernal-studio.metainfo.xml"
mime_file="$data_dir/mime/packages/kernal-studio.xml"
doc_dir="$data_dir/kernal-studio/doc"

# Tells the desktop about the changes; without these tools, it will see them later.
refresh_caches() {
    [ -z "$destdir" ] || return 0
    if command -v update-mime-database >/dev/null 2>&1; then
        update-mime-database "$data_dir/mime" 2>/dev/null || true
    fi
    if command -v update-desktop-database >/dev/null 2>&1; then
        update-desktop-database -q "$data_dir/applications" 2>/dev/null || true
    fi
    # An existing icon-theme.cache (often left by another application in
    # ~/.local, without index.theme) hides any icon it does not know about:
    # it must be regenerated. With neither cache nor index.theme, nothing to do.
    hicolor="$data_dir/icons/hicolor"
    if [ -f "$hicolor/icon-theme.cache" ] || [ -f "$hicolor/index.theme" ]; then
        if command -v gtk-update-icon-cache >/dev/null 2>&1; then
            gtk-update-icon-cache -q -f -t "$hicolor" 2>/dev/null || true
        fi
        # GTK decides whether the cache is up to date from the theme folder's date.
        touch "$hicolor" 2>/dev/null || true
    fi
}

if [ "$action" = uninstall ]; then
    for file in "$bin_file" "$desktop_file" "$icon_file" "$metainfo_file" "$mime_file"; do
        if [ -e "$destdir$file" ]; then
            rm -f -- "$destdir$file"
            echo "Removed: $destdir$file"
        fi
    done
    if [ -d "$destdir$doc_dir" ]; then
        rm -f -- "$destdir$doc_dir"/*.ksdoc
        rmdir -- "$destdir$doc_dir" "$destdir$data_dir/kernal-studio" 2>/dev/null || true
        echo "Removed: $destdir$doc_dir"
    fi
    refresh_caches
    echo "Kernal Studio is uninstalled from $prefix (the c64.toml configuration is kept)."
    exit 0
fi

binary="$root_dir/target/release/c64-ide"
if [ "$build" = yes ]; then
    echo "Building (cargo build --release --locked -p c64-ide)…"
    (cd "$root_dir" && cargo build --release --locked -p c64-ide)
fi
if [ ! -x "$binary" ]; then
    echo "Program not found: $binary" >&2
    echo "Build it first, without sudo: cargo build --release --locked -p c64-ide" >&2
    exit 1
fi

install -Dm755 "$binary" "$destdir$bin_file"
install -Dm644 "$root_dir/assets/icons/kernal-studio.svg" "$destdir$icon_file"
install -Dm644 "$packaging_dir/kernal-studio.metainfo.xml" "$destdir$metainfo_file"
install -Dm644 "$packaging_dir/kernal-studio-mime.xml" "$destdir$mime_file"

# Full path in the launcher: ~/.local/bin is not always in the PATH of the
# graphical session.
mkdir -p "$destdir$data_dir/applications"
sed -e "s|^TryExec=.*|TryExec=$bin_file|" \
    -e "s|^Exec=kernal-studio |Exec=\"$bin_file\" |" \
    "$packaging_dir/kernal-studio.desktop" >"$destdir$desktop_file"
chmod 644 "$destdir$desktop_file"

# Documentation packs: the installed folder mirrors the source folder.
if [ -d "$docs_src" ] && ls "$docs_src"/*.ksdoc >/dev/null 2>&1; then
    rm -f -- "$destdir$doc_dir"/*.ksdoc
    mkdir -p "$destdir$doc_dir"
    for pack in "$docs_src"/*.ksdoc; do
        install -m644 "$pack" "$destdir$doc_dir/"
    done
    docs_installed=yes
else
    docs_installed=no
fi

refresh_caches

echo "Kernal Studio is installed:"
echo "  $destdir$bin_file"
echo "  $destdir$desktop_file"
echo "  $destdir$icon_file"
echo "  $destdir$metainfo_file"
echo "  $destdir$mime_file"
if [ "$docs_installed" = yes ]; then
    echo "  $destdir$doc_dir ($(ls "$destdir$doc_dir" | wc -l) documentation packs)"
else
    echo "No documentation packs installed (none in $docs_src): see github.com/Kernal-Studio/docs."
fi

# User configuration: only for a per-user install.
if [ -z "$destdir" ] && [ "$(id -u)" -ne 0 ]; then
    case "${XDG_CONFIG_HOME:-}" in
        /*) config_dir="$XDG_CONFIG_HOME/kernal-studio" ;;
        *) config_dir="$HOME/.config/kernal-studio" ;;
    esac
    config_file="$config_dir/c64.toml"
    if [ -e "$config_file" ]; then
        echo "Configuration: $config_file (unchanged)"
    elif [ -f "$root_dir/c64.toml" ]; then
        mkdir -p "$config_dir"
        cp -- "$root_dir/c64.toml" "$config_file"
        echo "Configuration copied from the repository: $config_file"
    else
        echo "Configuration: set it up in File > Settings; it will be written to $config_file"
    fi
fi
