#!/bin/sh
# Builds Kernal Studio and packs it into
# target/package/kernal-studio-<version>-linux-<arch>.AppImage, for the
# architecture of this machine. Needs Docker, and nothing else.
#
#   packaging/linux/appimage/package.sh [--docs DIR]
#
# --docs: folder of documentation packs (.ksdoc) to include. Without it, they can
# be downloaded from the Settings of the IDE.
#
# Building in a container gives the same file on any distribution, and one that
# also runs on distributions older than this one (see Dockerfile). Its cache is
# in target/appimage.
set -eu

docs_src=
case "${1:-}" in
    "") ;;
    --docs)
        [ $# -eq 2 ] || { echo "--docs expects a folder." >&2; exit 2; }
        docs_src=$(CDPATH= cd -- "$2" && pwd)
        ls "$docs_src"/*.ksdoc >/dev/null 2>&1 || {
            echo "No documentation pack (.ksdoc) in $docs_src" >&2
            exit 2
        }
        ;;
    *) echo "Usage: $0 [--docs DIR]" >&2; exit 2 ;;
esac

packaging_dir=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
root_dir=$(CDPATH= cd -- "$packaging_dir/../../.." && pwd)
command -v docker >/dev/null 2>&1 || { echo "Docker is needed: docker not found." >&2; exit 1; }

image=kernal-studio-appimage
docker build -t "$image" "$packaging_dir"

# Created here, otherwise Docker would create them as root.
mkdir -p "$root_dir/target/appimage" "$root_dir/target/package"
set -- --rm --user "$(id -u):$(id -g)" \
    -v "$root_dir:/src:ro" \
    -v "$root_dir/target/appimage:/build" \
    -v "$root_dir/target/package:/package"
if [ -n "$docs_src" ]; then
    set -- "$@" -v "$docs_src:/docs:ro"
fi
# The container has no Git: give the build its commit and tag (decision 0004).
KERNAL_STUDIO_COMMIT=$(git -C "$root_dir" rev-parse --short=7 HEAD 2>/dev/null || true)
[ -n "${KERNAL_STUDIO_TAG:-}" ] ||
    KERNAL_STUDIO_TAG=$(git -C "$root_dir" describe --exact-match --tags HEAD 2>/dev/null || true)
set -- "$@" -e KERNAL_STUDIO_COMMIT="$KERNAL_STUDIO_COMMIT" -e KERNAL_STUDIO_TAG="$KERNAL_STUDIO_TAG" \
    -e GITHUB_REF_TYPE -e GITHUB_REF_NAME
docker run "$@" "$image" /src/packaging/linux/appimage/build.sh
