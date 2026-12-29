@echo off
setlocal

where cargo >nul 2>&1
if errorlevel 1 goto no_cargo

if defined LIBCLANG_PATH goto build
if exist "%ProgramFiles%\LLVM\bin\libclang.dll" set "LIBCLANG_PATH=%ProgramFiles%\LLVM\bin"

:build
pushd "%~dp0"
if errorlevel 1 goto failed

echo Building Koi (release) and installing it into PATH
cargo install --path . --locked
set "RESULT=%errorlevel%"
popd
if not "%RESULT%"=="0" goto failed
exit /b 0

:no_cargo
echo Cargo was not found. Install Rust from https://rustup.rs and open a new terminal.
exit /b 1

:failed
echo Koi was not installed. If it is running, quit it from the tray and try again.
echo The other build requirements are listed under "Getting started" in README.md.
exit /b 1
