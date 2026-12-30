# Installs the built program and checks the first run, the saved settings and the chosen link name.
param([Parameter(Mandatory)][string]$Installer)
$ErrorActionPreference = 'Stop'
$scheme = 'cwssmoke'
$data = Join-Path $env:APPDATA 'com.shawkygroup.whatsapp'

function Wait-For([string]$What, [scriptblock]$Check) {
  for ($i = 0; $i -lt 40; $i++) { if (& $Check) { Write-Host "ok: $What"; return }; Start-Sleep -Milliseconds 500 }
  Get-Process cws-whatsapp -ErrorAction SilentlyContinue | Format-List Id, MainWindowTitle | Out-String | Write-Host
  throw "failed: $What"
}
function Titles { @(Get-Process cws-whatsapp -ErrorAction SilentlyContinue | Where-Object MainWindowTitle | ForEach-Object MainWindowTitle) }
function Stop-App { Get-Process cws-whatsapp -ErrorAction SilentlyContinue | Stop-Process -Force; Start-Sleep 1 }

Start-Process $Installer -ArgumentList '/S' -Wait
$exe = Get-ChildItem $env:LOCALAPPDATA -Recurse -Filter 'cws-whatsapp.exe' -ErrorAction SilentlyContinue | Select-Object -First 1 -ExpandProperty FullName
if (-not $exe) { throw 'the program was not installed' }

Start-Process $exe
Wait-For 'first run opens the settings, not a site' { $t = Titles; $t.Count -eq 1 -and $t[0] -ne 'CWS WhatsApp' }
if (Test-Path "$data\settings.json") { throw 'settings were saved before anyone pressed save' }
Stop-App

New-Item -ItemType Directory -Force $data | Out-Null
[IO.File]::WriteAllText("$data\settings.json", '{"url":"https://example.com/","scheme":"' + $scheme + '"}')
Start-Process $exe
Wait-For 'saved settings open the site directly' { (Titles) -contains 'CWS WhatsApp' }
Wait-For 'the chosen link name opens this program' {
  $command = (Get-ItemProperty "HKCU:\Software\Classes\$scheme\shell\open\command" -ErrorAction SilentlyContinue).'(default)'
  $command -eq "`"$exe`" `"%1`""
}
$before = (Get-Process cws-whatsapp).Id
Start-Process "${scheme}://launch?session=s_smoketest12345"
Start-Sleep 4
$after = @(Get-Process cws-whatsapp).Id
if (Compare-Object @($before) @($after)) { throw 'the link opened a second copy' }
Write-Host 'ok: the link reaches the open window'
Stop-App
