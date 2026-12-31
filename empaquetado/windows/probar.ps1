# Instala, prueba, actualiza y desinstala. SOLO en GitHub: usa el equipo donde se ejecuta.
param(
  [Parameter(Mandatory)] [string] $Anterior,
  [Parameter(Mandatory)] [string] $Nuevo,
  [Parameter(Mandatory)] [string] $Probador,
  [Parameter(Mandatory)] [string] $Objeto
)
$ErrorActionPreference = 'Stop'
if ($env:GITHUB_ACTIONS -ne 'true') { throw 'Este guion instala y desinstala: solo se ejecuta en GitHub' }

$carpeta = "$env:LOCALAPPDATA\Programs\ShareDesktop"
$acceso = "$env:APPDATA\Microsoft\Windows\Start Menu\Programs\ShareDesktop.lnk"
$registro = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\{B0D4B6B7-5C0F-4B8E-9C57-0C6A5B7F2E11}_is1'
$datos = Join-Path $env:RUNNER_TEMP 'persona'
$programas = 'sharedesktop.exe', 'sharedesktop-host.exe', 'sharedesktop-receiver.exe'

function Paso($texto) { Write-Host "`n== $texto" }
function Ejecutar($ruta) {
  $p = Start-Process $ruta -ArgumentList '/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART' -Wait -PassThru
  $p.ExitCode
}
function Probar {
  & $Probador @args
  if ($LASTEXITCODE -ne 0) { throw "Falló: $args" }
}
function Huellas($raices, $filtro) {
  Get-ChildItem $raices -Recurse -File -Include $filtro | Sort-Object FullName |
    ForEach-Object { "$($_.FullName) $((Get-FileHash $_.FullName).Hash)" }
}
function Iguales($a, $b) { ($a -join "`n") -ceq ($b -join "`n") }

Paso 'Instalar la versión anterior'
if ((Ejecutar $Anterior) -ne 0) { throw 'No se instaló' }
foreach ($archivo in $programas + 'LICENCIAS.txt') { if (-not (Test-Path "$carpeta\$archivo")) { throw "Falta $archivo" } }
if (-not (Test-Path $acceso)) { throw 'Falta el acceso en Inicio' }
$antes = (Get-ItemProperty $registro).DisplayVersion

Paso 'Ningún programa pide las bibliotecas de C++ de Microsoft'
foreach ($programa in $programas) {
  $texto = [Text.Encoding]::Latin1.GetString([IO.File]::ReadAllBytes("$carpeta\$programa"))
  if ($texto -match '(?i)(vcruntime|msvcp)\d+[\w-]*\.dll') { throw "$programa pide $($Matches[0])" }
}

Paso 'Rutinas de NASM en los programas instalados'
Probar nasm "$carpeta\sharedesktop-host.exe" $Objeto
# `satd_sad` es del codificador. El receptor solo decodifica, y usa otras.
Probar nasm "$carpeta\sharedesktop-receiver.exe" "$(Split-Path $Objeto)\mc_luma.o"

# GitHub ejecuta todo como administrador, y ahí WebView2 no hace caso de la variable que
# abre su puerto de pruebas. Esta directiva sí la respeta. La máquina se desecha al acabar.
$directiva = 'HKLM:\SOFTWARE\Policies\Microsoft\Edge\WebView2\AdditionalBrowserArguments'
New-Item -Force $directiva | Out-Null
Set-ItemProperty $directiva 'sharedesktop.exe' '--remote-debugging-port=9333'

Paso 'Emparejar, ver y abrir la aplicación'
Probar emparejar $carpeta "$datos\datos"
Probar reconectar $carpeta "$datos\datos" --ventana
New-Item -ItemType Directory -Force "$datos\config\ShareDesktop" | Out-Null
Copy-Item "$PSScriptRoot\..\..\crates\settings\tests\muestras\v1.toml" "$datos\config\ShareDesktop\configuracion.toml"
& "$PSScriptRoot\pagina.ps1" -Aplicacion "$carpeta\sharedesktop.exe" -Datos $datos

# En los sitios de verdad solo hay señales, sin claves: el instalador no debe tocarlas.
$senales = "$env:LOCALAPPDATA\ShareDesktop", "$env:APPDATA\ShareDesktop"
foreach ($sitio in $senales) {
  New-Item -ItemType Directory -Force $sitio | Out-Null
  Set-Content "$sitio\senal.txt" 'No es una clave'
}
$raices = @("$datos\config", "$datos\datos") + $senales
$tipos = '*.toml', '*.key', '*.json', 'senal.txt'
$guardado = Huellas $raices $tipos
if ($guardado.Count -lt 7) { throw "No se crearon los datos de prueba: $guardado" }

Paso 'Con la aplicación abierta se niega y no cambia nada'
$abierta = & "$PSScriptRoot\pagina.ps1" -Aplicacion "$carpeta\sharedesktop.exe" -Datos $datos -DejarAbierta
$instalado = Huellas $carpeta '*'
if ((Ejecutar $Nuevo) -eq 0) { throw 'Actualizó con la aplicación abierta' }
if ((Ejecutar "$carpeta\unins000.exe") -eq 0) { throw 'Desinstaló con la aplicación abierta' }
if ($abierta.HasExited) { throw 'Cerró la aplicación sin permiso' }
if (-not (Iguales $instalado (Huellas $carpeta '*'))) { throw 'Cambió archivos' }
$abierta.CloseMainWindow() | Out-Null
if (-not $abierta.WaitForExit(10000)) { throw 'La aplicación no se cerró' }

Paso 'Actualizar encima'
if ((Ejecutar $Nuevo) -ne 0) { throw 'No se actualizó' }
$ahora = (Get-ItemProperty $registro).DisplayVersion
if ($ahora -eq $antes) { throw 'No cambió la versión' }
Write-Host "De $antes a $ahora"
if (-not (Iguales $guardado (Huellas $raices $tipos))) { throw 'Cambiaron los datos al actualizar' }
Probar reconectar $carpeta "$datos\datos"

Paso 'Desinstalar'
$guardado = Huellas $raices $tipos
if ((Ejecutar "$carpeta\unins000.exe") -ne 0) { throw 'No se desinstaló' }
# El desinstalador se copia a otro sitio y termina de borrar un momento después.
foreach ($i in 1..20) { if (-not (Test-Path $carpeta)) { break }; Start-Sleep -Milliseconds 500 }
foreach ($resto in $carpeta, $acceso, $registro) { if (Test-Path $resto) { throw "Quedó $resto" } }
if (-not (Iguales $guardado (Huellas $raices $tipos))) { throw 'Se borraron datos' }
Paso 'Todo bien'
