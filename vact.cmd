@echo off
setlocal EnableDelayedExpansion

if "%1"=="doctor" (
    npm.cmd --prefix apps/agent-runner run doctor
    exit /b %ERRORLEVEL%
)

if "%1"=="bench" (
    cargo run -p vactd -- bench
    exit /b %ERRORLEVEL%
)

:: Check if vactd is running
tasklist /fi "imagename eq vactd.exe" 2>NUL | find /i "vactd.exe" >NUL
if errorlevel 1 (
    echo [*] Starting vactd background kernel...
    start "" cargo run -p vactd -- start --overlay
    timeout /t 2 /nobreak >NUL
)

:: Dispatch to agent runner
npm.cmd --prefix apps/agent-runner run dev -- %*
