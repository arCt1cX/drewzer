#!/usr/bin/env bash
# Impacchetta l'APK di Drewzer TV con android/AndroidManifest.xml (cargo-apk non sa mettere il banner).
#
#   android/package.sh <release|debug> <out.apk> <keystore> <password> <target-triple>...
#
# Le librerie devono essere già compilate (es. `cargo apk build --lib --release`, che le lascia in
# target/<triple>/<profilo>/libdrewzer.so). Serve ANDROID_HOME (build-tools + platforms).
set -euo pipefail

profile="$1"; out="$2"; ks="$3"; pw="$4"; shift 4
root="$(cd "$(dirname "$0")/.." && pwd)"
sdk="${ANDROID_HOME:-${ANDROID_SDK_ROOT:?ANDROID_HOME non impostato}}"
bt="$(ls -d "$sdk"/build-tools/* | sort -V | tail -n1)"
jar="$(ls -d "$sdk"/platforms/android-* | sort -V | tail -n1)/android.jar"
exe=""; [ -f "$bt/aapt.exe" ] && exe=".exe"
apksigner="$bt/apksigner"; [ -f "$bt/apksigner.bat" ] && apksigner="$bt/apksigner.bat"

# versione dal Cargo.toml: 0.3.0 -> versionCode 16780216 (sempre maggiore di quelli di cargo-apk)
ver="$(grep -m1 '^version' "$root/Cargo.toml" | sed -E 's/.*"([^"]+)".*/\1/')"
IFS=. read -r maj min pat <<< "${ver%%-*}"
code=$((16777216 + maj * 100000 + min * 1000 + pat * 10))
dbg=false; [ "$profile" = "debug" ] && dbg=true

tmp="$(mktemp -d)"; trap 'rm -rf "$tmp"' EXIT
sed -e "s/@VERSION_CODE@/$code/" -e "s/@VERSION_NAME@/$ver/" -e "s/@DEBUGGABLE@/$dbg/" \
    "$root/android/AndroidManifest.xml" > "$tmp/AndroidManifest.xml"

"$bt/aapt$exe" package -f -M "$tmp/AndroidManifest.xml" -S "$root/android/res" -I "$jar" -F "$tmp/unaligned.apk"

mkdir -p "$tmp/stage"
for t in "$@"; do
    case "$t" in
        aarch64-linux-android) abi=arm64-v8a ;;
        armv7-linux-androideabi) abi=armeabi-v7a ;;
        i686-linux-android) abi=x86 ;;
        x86_64-linux-android) abi=x86_64 ;;
        *) echo "target sconosciuto: $t" >&2; exit 1 ;;
    esac
    so="$root/target/$t/$profile/libdrewzer.so"
    [ -f "$so" ] || { echo "manca $so" >&2; exit 1; }
    mkdir -p "$tmp/stage/lib/$abi"
    cp "$so" "$tmp/stage/lib/$abi/"
    (cd "$tmp/stage" && "$bt/aapt$exe" add "$tmp/unaligned.apk" "lib/$abi/libdrewzer.so" > /dev/null)
done

"$bt/zipalign$exe" -p -f 4 "$tmp/unaligned.apk" "$tmp/aligned.apk"
"$apksigner" sign --ks "$ks" --ks-pass "pass:$pw" --out "$out" "$tmp/aligned.apk"
echo "APK: $out (versione $ver, codice $code)"
