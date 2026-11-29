# Authenticode-signs our Windows binaries with the Timelapse Software code-signing PFX.
# Files that already carry a valid signature (drivers, vendor DLLs) keep theirs.
param([Parameter(Mandatory)][string]$Dir, [string[]]$Include = @('*.exe', '*.dll', '*.msi'))

if (-not $env:TIMEDESK_WINDOWS_PFX) {
  Write-Output "::notice::Windows binaries not signed: add TIMEDESK_WINDOWS_PFX to the repo secrets"
  exit 0
}

$signtool = Get-ChildItem "${env:ProgramFiles(x86)}\Windows Kits\10\bin\*\x64\signtool.exe" |
  Sort-Object FullName -Descending | Select-Object -First 1
if (-not $signtool) { throw "signtool.exe not found" }

$pfx = Join-Path $env:RUNNER_TEMP 'timedesk-sign.pfx'
[IO.File]::WriteAllBytes($pfx, [Convert]::FromBase64String($env:TIMEDESK_WINDOWS_PFX))
try {
  $files = Get-ChildItem $Dir -Recurse -File -Include $Include |
    Where-Object { (Get-AuthenticodeSignature -LiteralPath $_.FullName).Status -ne 'Valid' }
  foreach ($f in $files) {
    & $signtool.FullName sign /f $pfx /p $env:TIMEDESK_WINDOWS_PFX_PASSWORD /fd SHA256 `
      /tr http://timestamp.digicert.com /td SHA256 /d TimeDesk $f.FullName
    if ($LASTEXITCODE -ne 0) { throw "signtool failed on $($f.FullName)" }
  }
} finally {
  Remove-Item $pfx -Force
}
