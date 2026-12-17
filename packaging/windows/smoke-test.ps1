# Installs Chat App with its installer, opens it and takes a screenshot.
$ErrorActionPreference = 'Stop'
$dist = Resolve-Path (Join-Path $PSScriptRoot '..\..\dist')
$setup = Join-Path $dist 'ChatApp-Windows-Setup.exe'
$install = Start-Process -FilePath $setup -ArgumentList '/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART' -Wait -PassThru
if ($install.ExitCode -ne 0) { throw "The installer failed with exit code $($install.ExitCode)" }
$program = Join-Path $env:LOCALAPPDATA 'Programs\Chat App\bin\chat-app.exe'
if (-not (Test-Path $program)) { throw "Chat App is not at $program" }
$app = Start-Process -FilePath $program -PassThru
Start-Sleep -Seconds 20
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
$bounds = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
$bitmap = New-Object System.Drawing.Bitmap $bounds.Width, $bounds.Height
$graphics = [System.Drawing.Graphics]::FromImage($bitmap)
$graphics.CopyFromScreen($bounds.Location, [System.Drawing.Point]::Empty, $bounds.Size)
$bitmap.Save((Join-Path $dist 'screenshot-windows.png'), [System.Drawing.Imaging.ImageFormat]::Png)
if ($app.HasExited) { throw "Chat App closed by itself (exit code $($app.ExitCode))" }
$app.Refresh()
Write-Host "Chat App is running. Window title: '$($app.MainWindowTitle)'"
Stop-Process -Id $app.Id -Force
