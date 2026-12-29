#!/bin/sh
# Second half of package.sh, run inside the container: /src is the repository
# (read-only), /build the cache, /package the output and /docs, if it exists,
# the documentation packs.
set -eu

export HOME=/build CARGO_HOME=/build/cargo CARGO_TARGET_DIR=/build/target
cd /src
cargo build --release --locked -p c64-ide
version=$(cargo pkgid --locked -p c64-ide | sed 's/.*[#@]//')
arch=$(uname -m)

app=/build/AppDir
rm -rf "$app"
# The program finds its documentation packs from its own location: same layout
# as install.sh.
install -Dm755 -s "$CARGO_TARGET_DIR/release/c64-ide" "$app/usr/bin/kernal-studio"
install -Dm755 packaging/linux/appimage/AppRun "$app/AppRun"
install -Dm644 assets/icons/kernal-studio.svg \
    "$app/usr/share/icons/hicolor/scalable/apps/kernal-studio.svg"
install -Dm644 packaging/linux/kernal-studio.metainfo.xml \
    "$app/usr/share/metainfo/kernal-studio.metainfo.xml"
install -Dm644 packaging/linux/kernal-studio-mime.xml \
    "$app/usr/share/mime/packages/kernal-studio.xml"
# No TryExec: the program is not in the PATH, so desktops would hide the launcher.
mkdir -p "$app/usr/share/applications"
sed -e '/^#/d' -e '/^TryExec=/d' -e "\$aX-AppImage-Version=$version" \
    packaging/linux/kernal-studio.desktop >"$app/usr/share/applications/kernal-studio.desktop"
# What file managers and AppImage tools look for at the root.
ln -s usr/share/applications/kernal-studio.desktop "$app/kernal-studio.desktop"
ln -s usr/share/icons/hicolor/scalable/apps/kernal-studio.svg "$app/kernal-studio.svg"
install -m644 assets/icons/kernal-studio.png "$app/.DirIcon"
install -Dm644 assets/licenses/OpenH264.txt "$app/usr/share/licenses/OpenH264/LICENSE"
python3 packaging/notices.py "$app/usr/share/licenses/kernal-studio"
if [ -d /docs ]; then
    mkdir -p "$app/usr/share/kernal-studio/doc"
    install -m644 /docs/*.ksdoc "$app/usr/share/kernal-studio/doc/"
fi

licenses=/src/packaging/linux/appimage/licenses

# licences PACKAGE: copies the licences of a package of AlmaLinux, and stops the build if it
# finds none. Some packages leave theirs to another one made from the same sources, or mark it
# as documentation. libxcb has none at all: its text comes from its sources.
licences() {
    dest="$app/usr/share/licenses/$1"
    case "$1" in
        libstdc++) from=libgcc ;;
        libxkbcommon-x11) from=libxkbcommon ;;
        libX11-xcb) from=libX11-common ;;
        *) from=$1 ;;
    esac
    if [ -d "$licenses/$1" ]; then
        files=$(ls -d "$licenses/$1"/*)
    else
        files=$(rpm -q --licensefiles "$from")
        [ -n "$files" ] || files=$(rpm -q --docfiles "$from" | grep -E '/(COPYING|LICEN[CS]E)[^/]*$') || true
    fi
    found=
    for file in $files; do
        [ -f "$file" ] || continue
        install -Dm644 "$file" "$dest/${file##*/}"
        found=1
    done
    [ -n "$found" ] || { echo "No licence found for the package $1: see licences in $0" >&2; exit 1; }
}

# fallback GROUP LIBRARY...: libraries used only where the system lacks one of
# the group (see AppRun). The OpenGL and Vulkan drivers, libX11, libxcb and
# libwayland-client must always be those of the system.
fallback() {
    dir="$app/usr/lib/fallback/$1"
    shift
    mkdir -p "$dir"
    for lib in "$@"; do
        install -m755 "/usr/lib64/$lib" "$dir/"
        package=$(rpm -qf --qf '%{NAME}' "/usr/lib64/$lib")
        licences "$package"
    done
}
fallback alsa libasound.so.2
fallback stdc++ libstdc++.so.6
fallback udev libudev.so.1
# Together: libxkbcommon-x11 relies on the internals of the libxkbcommon of its version.
fallback xkbcommon libxkbcommon.so.0 libxkbcommon-x11.so.0 libxcb-xkb.so.1
fallback x11-xcb libX11-xcb.so.1
fallback xcursor libXcursor.so.1
fallback xi libXi.so.6
fallback xrender libXrender.so.1
fallback xfixes libXfixes.so.3
fallback wayland-egl libwayland-egl.so.1

# The runtime is static: it contains other projects. Its version is in the name of the folder,
# so that a new one stops the build until its licences are checked.
runtime_licenses="$licenses/runtime-$(cat /opt/appimage-runtime.version)"
[ -d "$runtime_licenses" ] || { echo "No licences for this AppImage runtime: $runtime_licenses" >&2; exit 1; }
install -Dm644 -t "$app/usr/share/licenses/appimage-runtime" "$runtime_licenses"/*

# An AppImage is the runtime followed by a squashfs image of the folder.
output="/package/kernal-studio-$version-linux-$arch.AppImage"
rm -f /build/app.squashfs
mksquashfs "$app" /build/app.squashfs -root-owned -noappend -comp zstd -no-progress -quiet
cat /opt/appimage-runtime /build/app.squashfs >"$output.part"
chmod 755 "$output.part"
mv -f "$output.part" "$output"
rm /build/app.squashfs
echo "Package: target/package/${output##*/}"
