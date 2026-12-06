@echo off
cd /d "%~dp0"
echo [1/2] Building AmideOS (wasm32 release-guest)...
cargo build --target wasm32-unknown-unknown --profile release-guest
if errorlevel 1 (
    echo [ERROR] Build failed!
    pause
    exit /b 1
)
echo [2/2] Launching AmideOS in espsim Studio...
if exist "c:\Users\mrvro\Developer\espemulator\target\release\espsim.exe" (
    "c:\Users\mrvro\Developer\espemulator\target\release\espsim.exe" gui --wasm "%~dp0target\wasm32-unknown-unknown\release-guest\amide_esp_os.wasm" %*
) else (
    espsim gui --wasm "%~dp0target\wasm32-unknown-unknown\release-guest\amide_esp_os.wasm" %*
)
