# Compila l'APK di Drewzer TV.  Uso:  .\android\build-apk.ps1 [-Target i686-linux-android] [-Release]
param([string[]]$Target = @("aarch64-linux-android", "armv7-linux-androideabi"), [switch]$Release)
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
    & cargo @a
    if ($LASTEXITCODE -ne 0) { throw "build $t fallita" }
}