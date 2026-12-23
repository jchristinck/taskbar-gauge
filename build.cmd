@echo off
rem Builds taskbar-gauge.exe and puts it next to this script.
rem Quit a running instance first, otherwise the EXE is locked.
cd /d "%~dp0"
cargo build --release --locked || exit /b 1
copy /y target\release\taskbar-gauge.exe . || exit /b 1
