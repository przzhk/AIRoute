# AIRoute: установка одной командой
# irm https://raw.githubusercontent.com/przzhk/AIRoute/main/install.ps1 | iex
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12

$url  = 'https://github.com/przzhk/AIRoute/releases/latest/download/AIRoute-setup.exe'
$file = Join-Path $env:TEMP 'AIRoute-setup.exe'

Write-Host ''
Write-Host '  AIRoute' -ForegroundColor Green
Write-Host '  Скачиваю последнюю версию...'
Invoke-WebRequest -Uri $url -OutFile $file -UseBasicParsing

Write-Host '  Устанавливаю...'
Get-Process -Name 'AIRoute','airoute' -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
Start-Process -FilePath $file -ArgumentList '/S' -Wait
Remove-Item $file -ErrorAction SilentlyContinue

# именно airoute.exe: рядом лежит сторож airoute-guard.exe, и по алфавиту он первый
$exe = Join-Path $env:LOCALAPPDATA 'AIRoute\airoute.exe'
if (Test-Path $exe) {
    Start-Process $exe
    Write-Host '  Готово. AIRoute запущена, значок в трее.' -ForegroundColor Green
} else {
    Write-Host '  Готово. Найди AIRoute в меню «Пуск».' -ForegroundColor Green
}
Write-Host ''
