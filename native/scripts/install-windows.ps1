#Requires -Version 5.1
<#
.SYNOPSIS
    Instala o host Native Messaging do Vydra no Google Chrome (Windows x64).

.DESCRIPTION
    Compila (ou copia) video-downloader-host.exe para
    %LOCALAPPDATA%\VideoDownloader\bin, grava o manifesto em
    %LOCALAPPDATA%\VideoDownloader\manifests e registra o host em
    HKCU\Software\Google\Chrome\NativeMessagingHosts\com.pedro.videodownloader.

    Nao requer privilegios de administrador e nao altera dados existentes.

.PARAMETER ExtensionId
    ID de 32 caracteres (a-p) exibido em chrome://extensions.

.PARAMETER Binary
    Caminho de um video-downloader-host.exe ja compilado. Sem ele, o script
    executa `cargo build --release --locked`.

.PARAMETER NoBuild
    Falha se o binario nao existir, em vez de compilar.

.PARAMETER Status
    Mostra o estado da instalacao (manifesto + registro) e encerra.

.EXAMPLE
    .\install-windows.ps1 aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa

.EXAMPLE
    .\install-windows.ps1 aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa -Binary .\video-downloader-host.exe
#>
[CmdletBinding()]
param(
    [Parameter(Position = 0)]
    [string]$ExtensionId,
    [string]$Binary,
    [switch]$NoBuild,
    [switch]$Status
)

$ErrorActionPreference = 'Stop'

$HostName = 'com.pedro.videodownloader'
$AppDir = Join-Path $env:LOCALAPPDATA 'VideoDownloader'
$BinDir = Join-Path $AppDir 'bin'
$HostPath = Join-Path $BinDir 'video-downloader-host.exe'
$ManifestPath = Join-Path $AppDir "manifests\$HostName.json"
$RegistryKey = "HKCU:\Software\Google\Chrome\NativeMessagingHosts\$HostName"
$ScriptDir = Split-Path -Parent $PSCommandPath
$NativeDir = Split-Path -Parent $ScriptDir
$ProjectDir = Split-Path -Parent $NativeDir

function Show-Status {
    $manifestExists = Test-Path $ManifestPath
    $registryExists = Test-Path $RegistryKey
    if (Test-Path $HostPath) {
        & $HostPath --install-status
        return
    }
    [pscustomobject]@{
        hostName = $HostName
        os = 'windows'
        hostPath = $HostPath
        hostExists = $false
        manifestPath = $ManifestPath
        manifestExists = $manifestExists
        registryKey = $RegistryKey
        registryInstalled = $registryExists
    } | ConvertTo-Json -Depth 4
}

if ($Status) {
    Show-Status
    exit 0
}

if ([string]::IsNullOrWhiteSpace($ExtensionId) -or $ExtensionId -notmatch '^[a-p]{32}$') {
    Write-Error 'Informe o ID de 32 caracteres (a-p) exibido em chrome://extensions com o modo desenvolvedor ativo.'
    exit 1
}

if ([string]::IsNullOrWhiteSpace($Binary)) {
    if ($NoBuild) {
        $Binary = Join-Path $NativeDir 'target\release\video-downloader-host.exe'
    } else {
        if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) {
            Write-Error 'cargo nao encontrado. Instale o Rust (https://rustup.rs) ou use -Binary com um host compilado.'
            exit 1
        }
        Write-Host 'Compilando o host (release)...'
        Push-Location $NativeDir
        try {
            & cargo build --release --locked
            if ($LASTEXITCODE -ne 0) {
                throw "cargo build falhou com codigo $LASTEXITCODE"
            }
        } finally {
            Pop-Location
        }
        $Binary = Join-Path $NativeDir 'target\release\video-downloader-host.exe'
    }
}

if (-not (Test-Path $Binary)) {
    Write-Error "Binario nao encontrado: $Binary"
    exit 1
}

New-Item -ItemType Directory -Force -Path $BinDir | Out-Null
$source = [System.IO.Path]::GetFullPath((Resolve-Path $Binary).Path)
$target = [System.IO.Path]::GetFullPath($HostPath)
if ($source -ne $target) {
    Copy-Item -Force -Path $source -Destination $target
    Write-Host "Binario instalado em: $HostPath"
} else {
    Write-Host "Binario ja esta em: $HostPath"
}

& $HostPath --install-host $ExtensionId
if ($LASTEXITCODE -ne 0) {
    Write-Error 'Falha ao registrar o host no Chrome.'
    exit 1
}

Write-Host ''
Write-Host 'Diagnostico:'
& $HostPath --check
Write-Host ''
Write-Host 'Proximos passos:'
Write-Host '  1. Recarregue a extensao em chrome://extensions (botao Atualizar).'
Write-Host '  2. Feche e reabra o Chrome para o Native Messaging valer.'
Write-Host '  3. Abra o popup e confirme o status Conectado.'
Write-Host ''
Write-Host "Projeto: $ProjectDir"
