# Build environment of the AppImage, used by packaging/linux/appimage/package.sh.
#
# A program runs with the glibc it was linked with or a later one: AlmaLinux 9
# (glibc 2.34) covers RHEL 9, Debian 12, Ubuntu 22.04 and everything after them.
FROM almalinux:9

# Rust comes from the signed packages of the distribution, which follow the stable
# releases. The libraries of the last lines are the fallback ones of the AppImage (build.sh).
RUN dnf install -y --setopt=install_weak_deps=False \
        cargo rust rust-src gcc gcc-c++ make cmake perl pkgconf-pkg-config python3 squashfs-tools \
        alsa-lib-devel systemd-devel \
        libxkbcommon libxkbcommon-x11 libxcb \
        libX11-xcb libXcursor libXi libXrender libXfixes libwayland-egl \
    && dnf clean all

# Program put at the head of the AppImage, which mounts it. It is static: no
# libfuse2 needed, which recent distributions no longer install. The licences of what it
# contains are in licenses/runtime-<version>: check them with each new version.
ARG RUNTIME_VERSION=20251108
RUN set -eu; \
    arch=$(uname -m); \
    case "$arch" in \
        x86_64) sum=2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d ;; \
        aarch64) sum=00cbdfcf917cc6c0ff6d3347d59e0ca1f7f45a6df1a428a0d6d8a78664d87444 ;; \
        *) echo "Unsupported architecture: $arch" >&2; exit 1 ;; \
    esac; \
    curl -fsSL -o /opt/appimage-runtime \
        "https://github.com/AppImage/type2-runtime/releases/download/$RUNTIME_VERSION/runtime-$arch"; \
    echo "$sum  /opt/appimage-runtime" | sha256sum -c -; \
    echo "$RUNTIME_VERSION" >/opt/appimage-runtime.version
