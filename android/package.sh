#!/usr/bin/env bash
# Impacchetta l'APK di Drewzer TV con android/AndroidManifest.xml (cargo-apk non sa mettere il banner).
# Telefono: MANIFEST=android/phone/AndroidManifest.xml RES=android/phone-res TARGET_DIR=target/phone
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
manifest="${MANIFEST:-$root/android/AndroidManifest.xml}"
res="${RES:-$root/android/res}"
tdir="${TARGET_DIR:-$root/target}"
case "$tdir" in /*|[A-Za-z]:*) ;; *) tdir="$root/$tdir" ;; esac

tmp="$(mktemp -d)"; trap 'rm -rf "$tmp"' EXIT
sed -e "s/@VERSION_CODE@/$code/" -e "s/@VERSION_NAME@/$ver/" -e "s/@DEBUGGABLE@/$dbg/" \
    "$manifest" > "$tmp/AndroidManifest.xml"

"$bt/aapt$exe" package -f -M "$tmp/AndroidManifest.xml" -S "$res" -I "$jar" -F "$tmp/unaligned.apk"

# codice Java accanto al manifest (telefono: servizio di riproduzione) -> classes.dex
jsrc="$(dirname "$manifest")/java"
if [ -d "$jsrc" ]; then
    javac="javac"; [ -n "${JAVA_HOME:-}" ] && javac="$JAVA_HOME/bin/javac"
    d8="$bt/d8"; [ -f "$bt/d8.bat" ] && d8="$bt/d8.bat"
    mkdir -p "$tmp/classes" "$tmp/dex"
    "$javac" -nowarn -Xlint:-options -source 8 -target 8 -bootclasspath "$jar" -encoding UTF-8 -d "$tmp/classes" $(find "$jsrc" -name "*.java")
    "$d8" --release --min-api 26 --lib "$jar" --output "$tmp/dex" $(find "$tmp/classes" -name "*.class")
    (cd "$tmp/dex" && "$bt/aapt$exe" add "$tmp/unaligned.apk" classes.dex > /dev/null)
fi

mkdir -p "$tmp/stage"
for t in "$@"; do
    case "$t" in
        aarch64-linux-android) abi=arm64-v8a ;;
        armv7-linux-androideabi) abi=armeabi-v7a ;;
        i686-linux-android) abi=x86 ;;
        x86_64-linux-android) abi=x86_64 ;;
        *) echo "target sconosciuto: $t" >&2; exit 1 ;;
    esac
    so="$tdir/$t/$profile/libdrewzer.so"
    [ -f "$so" ] || { echo "manca $so" >&2; exit 1; }
    mkdir -p "$tmp/stage/lib/$abi"
    cp "$so" "$tmp/stage/lib/$abi/"
    (cd "$tmp/stage" && "$bt/aapt$exe" add "$tmp/unaligned.apk" "lib/$abi/libdrewzer.so" > /dev/null)
done

"$bt/zipalign$exe" -p -f 4 "$tmp/unaligned.apk" "$tmp/aligned.apk"
"$apksigner" sign --ks "$ks" --ks-pass "pass:$pw" --out "$out" "$tmp/aligned.apk"
echo "APK: $out (versione $ver, codice $code)"
