# A DXF opened by AutoCAD's own engine, headless (accoreconsole): AUDIT without fixing, the
# number of layers, entities and texts, and a save as DWG. AutoCAD discards a DXF it cannot read
# ("Invalid or incomplete DXF input"), which is what this is for: AutoCAD 2027 refused our first
# DXF without a plot style on each layer.
#
#   powershell -File tools/verify/autocad_audit.ps1 file.dxf [path\to\accoreconsole.exe]
#
# Exit code 0 when AutoCAD opened the file, found no errors and saved it.
param(
  [Parameter(Mandatory = $true)][string]$Dxf,
  [string]$Console = "C:\Program Files\Autodesk\AutoCAD 2027\accoreconsole.exe"
)
$ErrorActionPreference = "Stop"
$dxfPath = (Resolve-Path $Dxf).Path
$work = Join-Path ([IO.Path]::GetTempPath()) ("openklic-audit-" + [Guid]::NewGuid().ToString("N"))
New-Item -ItemType Directory -Path $work | Out-Null
$dwg = Join-Path $work "audit.dwg"
$script = Join-Path $work "audit.scr"
@(
  "_.AUDIT",
  "_N",
  '(setq n 0 l (tblnext "LAYER" T)) (while l (setq n (1+ n) l (tblnext "LAYER"))) (princ (strcat "\nOPENKLIC LAYERS " (itoa n)))',
  '(princ (strcat "\nOPENKLIC ENTITIES " (itoa (sslength (ssget "X")))))',
  '(princ (strcat "\nOPENKLIC TEXTS " (itoa (if (setq s (ssget "X" (list (cons 0 "TEXT")))) (sslength s) 0))))',
  "_.SAVEAS 2018 `"$dwg`"",
  "_.QUIT _Y"
) | Set-Content -Encoding ascii $script
# The console runs from the scratch folder, so that its crash reports land there too.
Push-Location $work
try {
  $out = & $Console /i $dxfPath /s $script /l en-US 2>&1
} finally {
  Pop-Location
}
$text = ($out -join "`n") -replace "`0", ""
$lines = $text -split "`n" | Where-Object { $_ -match "Total errors|^OPENKLIC [A-Z]+ [0-9]+|nvalid|Did not receive" } | Select-Object -Unique
$lines | ForEach-Object { Write-Output $_.Trim() }
$saved = Test-Path $dwg
Write-Output "saved as DWG: $saved"
$clean = $text -match "Total errors found 0 fixed 0"
Remove-Item -Recurse -Force $work
if ($saved -and $clean) { exit 0 } else { exit 1 }
