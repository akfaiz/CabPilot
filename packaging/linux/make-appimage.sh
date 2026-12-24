#!/bin/sh
# Lays out the AppDir and packs it: an AppImage is its runtime followed by a squashfs image.
# Runs in the "appimage" stage of the Dockerfile beside it.
set -eu
version=$1
app=/AppDir

# Everything the app links must be here or on every desktop. A new library stops the build,
# so that somebody decides whether to bundle it.
bundled='libxkbcommon.so.0 libxkbcommon-x11.so.0 libxcb-xkb.so.1'
expected="$bundled linux-vdso.so.1 libc.so.6 libm.so.6 libgcc_s.so.1 libxcb.so.1 libXau.so.6 libXdmcp.so.6 libbsd.so.0 libmd.so.0 libfontconfig.so.1 libfreetype.so.6 libexpat.so.1 libuuid.so.1 libz.so.1 libpng16.so.16 libbrotlidec.so.1 libbrotlicommon.so.1"
for library in $(ldd /built/cabpilot | awk '$1 !~ /ld-linux/ { print $1 }'); do
    case " $expected " in
        *" $library "*) ;;
        *) echo "cabpilot links $library, which nobody has decided about" >&2; exit 1 ;;
    esac
done
# The game's Wine has only the system's DLLs.
if x86_64-w64-mingw32-objdump -p /built/cabpilot_telemetry.dll | grep -iE 'DLL Name: lib(gcc|winpthread|stdc)'; then
    echo "the plugin links a DLL of the compiler" >&2
    exit 1
fi

mkdir -p "$app/usr/bin" "$app/usr/lib" "$app/usr/share/doc/cabpilot" \
    "$app/usr/share/applications" "$app/usr/share/icons/hicolor/256x256/apps"
# The app looks for the plugin beside itself.
cp /built/cabpilot /built/cabpilot_telemetry.dll "$app/usr/bin/"
for library in $bundled; do
    cp -L "/usr/lib/x86_64-linux-gnu/$library" "$app/usr/lib/"
done

cp packaging/linux/cabpilot.desktop "$app/"
cp packaging/linux/cabpilot.desktop "$app/usr/share/applications/"
cp apps/desktop/assets/icons/app-256.png "$app/cabpilot.png"
cp apps/desktop/assets/icons/app-256.png "$app/usr/share/icons/hicolor/256x256/apps/cabpilot.png"
ln -s cabpilot.png "$app/.DirIcon"
ln -s usr/bin/cabpilot "$app/AppRun"

doc=$app/usr/share/doc/cabpilot
cp LICENSE "$doc/LICENSE.txt"
cp PLUGIN-EXCEPTION.txt "$doc/"
cp -r licenses "$doc/licenses"
for package in libxkbcommon0 libxkbcommon-x11-0 libxcb-xkb1 mingw-w64-x86-64-dev; do
    cp -L "/usr/share/doc/$package/copyright" "$doc/licenses/$package.txt"
done
chmod -R u=rwX,go=rX "$app"
chmod 755 "$app/usr/bin/cabpilot"

mkdir -p /out
mksquashfs "$app" /out/image.squashfs -root-owned -noappend -comp zstd -no-progress -quiet
file=/out/CabPilot-$version-x86_64.AppImage
cat /runtime /out/image.squashfs > "$file"
chmod 755 "$file"
rm /out/image.squashfs
