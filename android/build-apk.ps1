# Compila l'APK di Drewzer TV.  Uso:  .\android\build-apk.ps1 [-Target i686-linux-android] [-Release]
# Telefono:  .\android\build-apk.ps1 -Phone [-Target x86_64-linux-android]  (librerie in target\phone)
param([string[]]$Target = @(), [switch]$Release, [switch]$Phone)
if ($Target.Count -eq 0) { $Target = if ($Phone) { @("aarch64-linux-android") } else { @("aarch64-linux-android", "armv7-linux-androideabi") } }
$ErrorActionPreference = "Continue"
$env:RUSTUP_HOME = "D:\dev\rustup"; $env:CARGO_HOME = "D:\dev\cargo"
$sdk = "$env:LOCALAPPDATA\Android\Sdk"; $ndk = "$sdk\ndk\27.2.12479018"
$env:ANDROID_HOME = $sdk; $env:ANDROID_SDK_ROOT = $sdk; $env:ANDROID_NDK_ROOT = $ndk; $env:ANDROID_NDK = $ndk
$env:JAVA_HOME = "D:\Android Studio\jbr"
$env:LIBCLANG_PATH = "D:\dev\libclang"
$llvm = "$ndk\toolchains\llvm\prebuilt\windows-x86_64"
$env:BINDGEN_EXTRA_CLANG_ARGS = "--sysroot=$($llvm -replace '\\','/')/sysroot -isystem $($llvm -replace '\\','/')/lib/clang/18/include"
$env:PATH = "D:\dev\cargo\bin;D:\dev\winlibs\mingw64\bin;$env:PATH"
Set-Location (Split-Path $PSScriptRoot)
foreach ($t in $Target) {
    $a = @("apk", "build", "--lib", "--target", $t)
    if ($Release) { $a += "--release" }
    # telefono: altra cartella di build, così non si ricompila tutto passando da TV a telefono
    if ($Phone) { $a += @("--features", "phone"); $env:CARGO_TARGET_DIR = "D:\drewzer\target\phone" } else { Remove-Item Env:CARGO_TARGET_DIR -ErrorAction SilentlyContinue }
    & cargo @a
    if ($LASTEXITCODE -ne 0) { throw "build $t fallita" }
}