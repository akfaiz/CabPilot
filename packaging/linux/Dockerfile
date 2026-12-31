# Builds the CabPilot AppImage (x86_64) and runs the Linux checks. Run it through
# scripts/build-appimage.ps1, which writes the license notices the last stage takes.
#
#   tools        compilers and libraries, nothing of the project
#   check        both of the next two, which can run at the same time
#   check-linux  clippy and the tests on Linux
#   check-wine   the plugin's tests and the telemetry link under Wine
#   build        the app for Linux and the plugin for the game (a Windows DLL)
#   appimage     the finished file, /out/cabpilot-<version>-linux-x86_64.AppImage, and its .zsync

# Debian 13: its Wine 10 is close to the current Proton. The app then needs a recent glibc too.
ARG RUST_VERSION=1.100.1
FROM docker.io/library/rust:${RUST_VERSION}-trixie AS tools
RUN apt-get update \
    && apt-get install -y --no-install-recommends \
        gcc-mingw-w64-x86-64 pkg-config \
        libfontconfig-dev libfreetype-dev libwayland-dev libxcb1-dev \
        libxkbcommon-dev libxkbcommon-x11-dev \
    && rm -rf /var/lib/apt/lists/* \
    && rustup target add x86_64-pc-windows-gnu \
    && rustup component add clippy
WORKDIR /src

FROM tools AS source
COPY Cargo.toml Cargo.lock ./
COPY crates crates
COPY tools tools
COPY apps/desktop apps/desktop
# The map preview draws with the tablet's style and glyphs.
COPY apps/android/app/src/main/assets apps/android/app/src/main/assets
COPY docs/protocol/fixtures docs/protocol/fixtures

FROM source AS check-linux
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,id=cabpilot-check,target=/src/target \
    cargo clippy --locked --workspace --all-targets -- -D warnings \
    && cargo test --locked --workspace --no-fail-fast \
    && touch /passed

# The Windows half of the telemetry link is tested where players use it: under Wine.
FROM source AS check-wine
RUN apt-get update \
    && apt-get install -y --no-install-recommends wine wine64 procps \
    && rm -rf /var/lib/apt/lists/*
ENV WINEDEBUG=-all \
    CARGO_TARGET_X86_64_PC_WINDOWS_GNU_RUNNER=wine
COPY packaging/linux/test-proton-link.sh packaging/linux/
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,id=cabpilot-check-wine,target=/src/target \
    cargo test --locked --target x86_64-pc-windows-gnu -p telemetry-ipc -p telemetry-plugin \
    && sh packaging/linux/test-proton-link.sh \
    && touch /passed

FROM scratch AS check
COPY --from=check-linux /passed /linux
COPY --from=check-wine /passed /wine

FROM source AS build
# RPATH, not RUNPATH: the bundled libraries must also find each other through it.
ENV CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_RUSTFLAGS="-C link-arg=-Wl,--disable-new-dtags,-rpath,\$ORIGIN/../lib"
# No build time in the plugin. The app offers a plugin update whenever the bytes differ.
# The linker strips it, as the strip command would write the time into it again.
ENV CARGO_TARGET_X86_64_PC_WINDOWS_GNU_RUSTFLAGS="-C strip=symbols -C link-arg=-Wl,--no-insert-timestamp"
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,id=cabpilot-build,target=/src/target \
    cargo build --locked --release --target x86_64-unknown-linux-gnu -p cabpilot-desktop \
    && cargo build --locked --release --target x86_64-pc-windows-gnu -p telemetry-plugin \
    && mkdir /built \
    && cp target/x86_64-unknown-linux-gnu/release/cabpilot \
          target/x86_64-pc-windows-gnu/release/cabpilot_telemetry.dll /built/ \
    && strip /built/cabpilot

FROM build AS appimage
ARG VERSION
ADD --checksum=sha256:2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d \
    https://github.com/AppImage/type2-runtime/releases/download/20251108/runtime-x86_64 /runtime
# It brings mksquashfs, desktop-file-validate and zsyncmake. Unpacked, as a container has no FUSE.
ADD --checksum=sha256:ed4ce84f0d9caff66f50bcca6ff6f35aae54ce8135408b3fa33abfc3cb384eb0 --chmod=755 \
    https://github.com/AppImage/appimagetool/releases/download/1.9.1/appimagetool-x86_64.AppImage /appimagetool
RUN cd /opt && /appimagetool --appimage-extract > /dev/null && rm /appimagetool
COPY packaging/linux/cabpilot.desktop packaging/linux/make-appimage.sh packaging/linux/
COPY LICENSE PLUGIN-EXCEPTION.txt ./
COPY target/appimage-licenses licenses
RUN sh packaging/linux/make-appimage.sh "$VERSION"
