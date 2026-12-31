# Abre la aplicación indicada con datos temporales y comprueba que su página funciona.
#
#   pagina.ps1 -Aplicacion RUTA -Datos CARPETA [-SinLicencias] [-DejarAbierta]
param(
  [Parameter(Mandatory)] [string] $Aplicacion,
  [Parameter(Mandatory)] [string] $Datos,
  [switch] $SinLicencias,
  [switch] $DejarAbierta
)
$ErrorActionPreference = 'Stop'
$puerto = 9333
$carpetas = @{ APPDATA = "$Datos\config"; LOCALAPPDATA = "$Datos\datos"; WEBVIEW2_USER_DATA_FOLDER = "$Datos\webview" }
$carpetas.Values | ForEach-Object { New-Item -ItemType Directory -Force $_ | Out-Null }

# Solo para el proceso que se abre: las variables se restauran enseguida.
$antes = @{}
$nuevas = $carpetas + @{ WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = "--remote-debugging-port=$puerto" }
foreach ($nombre in $nuevas.Keys) {
  $antes[$nombre] = [Environment]::GetEnvironmentVariable($nombre)
  [Environment]::SetEnvironmentVariable($nombre, $nuevas[$nombre])
}
try { $proceso = Start-Process $Aplicacion -PassThru }
finally { foreach ($nombre in $antes.Keys) { [Environment]::SetEnvironmentVariable($nombre, $antes[$nombre]) } }

function Pedir($direccion, $expresion) {
  $canal = [Net.WebSockets.ClientWebSocket]::new()
  $limite = [Threading.CancellationTokenSource]::new(15000).Token
  try {
    $canal.ConnectAsync([Uri]$direccion, $limite).GetAwaiter().GetResult() | Out-Null
    $orden = @{ id = 1; method = 'Runtime.evaluate'; params = @{ expression = $expresion; awaitPromise = $true; returnByValue = $true } } | ConvertTo-Json -Depth 5 -Compress
    $canal.SendAsync([ArraySegment[byte]]::new([Text.Encoding]::UTF8.GetBytes($orden)), 'Text', $true, $limite).GetAwaiter().GetResult() | Out-Null
    $trozo = [byte[]]::new(65536); $texto = [IO.MemoryStream]::new()
    do {
      $leido = $canal.ReceiveAsync([ArraySegment[byte]]::new($trozo), $limite).GetAwaiter().GetResult()
      $texto.Write($trozo, 0, $leido.Count)
    } until ($leido.EndOfMessage)
    $respuesta = [Text.Encoding]::UTF8.GetString($texto.ToArray()) | ConvertFrom-Json
    if ($respuesta.result.exceptionDetails) { throw "La página falló: $($respuesta.result.exceptionDetails | ConvertTo-Json -Depth 5)" }
    $respuesta.result.result.value
  }
  finally { $canal.Dispose() }
}

$bien = $false
try {
  $pagina = $null
  # La primera vez, WebView2 tarda bastante en un equipo recién creado.
  foreach ($i in 1..180) {
    if ($proceso.HasExited) { throw "La aplicación se cerró con el código $($proceso.ExitCode)" }
    # El título solo cambia cuando la página ya recibió el estado desde Rust.
    try { $pagina = (Invoke-RestMethod "http://127.0.0.1:$puerto/json") | Where-Object title -eq 'ShareDesktop: Inicio'; $ultimo = '' } catch { $ultimo = "$_" }
    if ($pagina) { break }
    Start-Sleep -Milliseconds 500
  }
  if (-not $pagina) {
    # Para saber por qué sin poder mirar la pantalla.
    $proceso.Refresh()
    Write-Host "Ventana: '$($proceso.MainWindowTitle)'. Último error: $ultimo"
    try { (Invoke-WebRequest -UseBasicParsing "http://127.0.0.1:$puerto/json").Content | Write-Host } catch { }
    Get-CimInstance Win32_Process -Filter "Name='msedgewebview2.exe'" | ForEach-Object { Write-Host $_.CommandLine }
    throw 'La página no llegó a dibujarse'
  }
  $proceso.Refresh()
  if ($proceso.MainWindowTitle -ne 'ShareDesktop') { throw "Título inesperado: '$($proceso.MainWindowTitle)'" }
  $version = Pedir $pagina.webSocketDebuggerUrl 'v.version'
  Write-Host "La aplicación $version abre y dibuja su página"
  if (-not $SinLicencias) {
    $abrir = "ir('ajustes'); [...document.querySelectorAll('button')].find((b) => b.textContent === 'Licencias').click(); " +
      "new Promise((r) => setTimeout(r, 1500)).then(() => document.getElementById('licencias').open ? document.getElementById('licencias-texto').textContent.length : 0)"
    $letras = Pedir $pagina.webSocketDebuggerUrl $abrir
    if ($letras -lt 50000) { throw "Ajustes no muestra las licencias: $letras letras" }
    Write-Host "Ajustes muestra las licencias: $letras letras"
  }
  $bien = $true
}
finally {
  if (-not ($bien -and $DejarAbierta) -and -not $proceso.HasExited) {
    $proceso.CloseMainWindow() | Out-Null
    if (-not $proceso.WaitForExit(10000)) { $proceso.Kill(); throw 'La aplicación no se cerró al pedírselo' }
  }
}
if ($DejarAbierta) { $proceso }
