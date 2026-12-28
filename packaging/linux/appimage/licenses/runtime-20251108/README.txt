The AppImage starts with the static runtime of https://github.com/AppImage/type2-runtime,
release 20251108, which contains the code below. Each text comes from the sources of that version.

type2-runtime  20251108  MIT           https://github.com/AppImage/type2-runtime
libfuse        3.15.0    LGPL-2.1      https://github.com/libfuse/libfuse
squashfuse     0.5.2     BSD-2-Clause  https://github.com/vasi/squashfuse
zstd           1.5.6     BSD-3-Clause  https://github.com/facebook/zstd
zlib           1.3.1     Zlib          https://github.com/madler/zlib
musl           1.2.5     MIT           https://musl.libc.org
mimalloc       2.1.7     MIT           https://github.com/microsoft/mimalloc

libfuse is modified by patches/libfuse/mount.c.diff of type2-runtime, whose scripts also rebuild
the runtime from these sources.
