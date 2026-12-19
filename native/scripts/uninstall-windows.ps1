#Requires -Version 5.1
<#
.SYNOPSIS
    Desinstala o host Native Messaging do Vydra no Windows.

.DESCRIPTION
    Remove a chave HKCU do Chrome, o manifesto e (por padrao) o executavel
    instalado em %LOCALAPPDATA%\VideoDownloader\bin.

    Configuracao (config.json), banco (history.sqlite3), logs, locks e os
    arquivos baixados NAO sao removidos. Use -KeepBinary para manter tambem o
    executavel.

.PARAMETER KeepBinary
    Mantem video-downloader-host.exe instalado.

.PARAMETER Status
    Mostra o estado da instalacao e encerra.

.EXAMPLE
    .\uninstall-windows.ps1

.EXAMPLE
    .\uninstall-windows.ps1 -KeepBinary
#>
[CmdletBinding()]
param(
    [switch]$KeepBinary,
    [switch]$Status
)

$ErrorActionPreference = 'Stop'

$HostName = 'com.pedro.videodownloader'
$AppDir = Join-Path $env:LOCALAPPDATA 'VideoDownloader'
$BinDir = Join-Path $AppDir 'bin'
$HostPath = Join-Path $BinDir 'video-downloader-host.exe'
$ManifestPath = Join-Path $AppDir "manifests\$HostName.json"
$RegistryKey = "HKCU:\Software\Google\Chrome\NativeMessagingHosts\$HostName"

function Show-Status {
    if (Test-Path $HostPath) {
        & $HostPath --install-status
        return
    }
    [pscustomobject]@{
        hostName = $HostName
        hostPath = $HostPath
        hostExists = $false
        manifestPath = $ManifestPath
        manifestExists = (Test-Path $ManifestPath)
        registryKey = $RegistryKey
        registryInstalled = (Test-Path $RegistryKey)
    } | ConvertTo-Json -Depth 4
}

if ($Status) {
    Show-Status
    exit 0
}

if (Test-Path $HostPath) {
    & $HostPath --uninstall-host
    if ($LASTEXITCODE -ne 0) {
        Write-Warning 'O host nao conseguiu remover o registro; tentando diretamente.'
    }
}

if (Test-Path $RegistryKey) {
    Remove-Item -Path $RegistryKey -Recurse -Force
    Write-Host "Registro removido: $RegistryKey"
}

if (Test-Path $ManifestPath) {
    Remove-Item -Force -Path $ManifestPath
    Write-Host "Manifesto removido: $ManifestPath"
}

if (-not $KeepBinary -and (Test-Path $HostPath)) {
    Remove-Item -Force -Path $HostPath
    Write-Host "Executavel removido: $HostPath"
}

if (Test-Path $BinDir) {
    $remaining = Get-ChildItem -Force -Path $BinDir
    if (-not $remaining) {
        Remove-Item -Force -Path $BinDir
    }
}

Write-Host ''
Write-Host 'Configuracao, banco, logs e downloads foram preservados em:'
Write-Host "  $AppDir"
Write-Host 'Feche e reabra o Chrome para concluir.'
