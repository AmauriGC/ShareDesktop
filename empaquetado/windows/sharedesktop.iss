; Instalador de Windows, para Inno Setup 6. Se compila en GitHub con:
;   ISCC /DVersion=0.1.0 /DNumero=0.1.0 /DProgramas=... /DLicencias=... /O... /F... sharedesktop.iss

#ifndef Version
  #error Falta /DVersion
#endif

[Setup]
; No cambiar nunca: es lo que reconoce una versión anterior.
AppId={{B0D4B6B7-5C0F-4B8E-9C57-0C6A5B7F2E11}
AppName=ShareDesktop
AppVersion={#Version}
AppVerName=ShareDesktop {#Version}
AppPublisher=AmauriGC
AppPublisherURL=https://github.com/AmauriGC/ShareDesktop
VersionInfoVersion={#Numero}
; Fuera de %LOCALAPPDATA%\ShareDesktop, donde están las claves y los emparejamientos.
DefaultDirName={localappdata}\Programs\ShareDesktop
DisableDirPage=yes
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
; Lo comprueba el código de abajo, que avisa y no cierra nada.
CloseApplications=no
SetupIconFile=..\..\apps\desktop\icons\icon.ico
UninstallDisplayIcon={app}\sharedesktop.exe
UninstallDisplayName=ShareDesktop
WizardStyle=modern
Compression=lzma2/max
SolidCompression=yes

[Languages]
Name: "es"; MessagesFile: "compiler:Languages\Spanish.isl"

[Files]
Source: "{#Programas}\sharedesktop.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Programas}\sharedesktop-host.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Programas}\sharedesktop-receiver.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Licencias}"; DestDir: "{app}"; DestName: "LICENCIAS.txt"; Flags: ignoreversion

[Icons]
Name: "{userprograms}\ShareDesktop"; Filename: "{app}\sharedesktop.exe"

[Run]
Filename: "{app}\sharedesktop.exe"; Description: "Abrir ShareDesktop"; Flags: nowait postinstall skipifsilent

[Code]
const
  WebView2 = 'Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}';
  PaginaWebView2 = 'https://developer.microsoft.com/microsoft-edge/webview2/';

{ Windows no deja escribir en un programa que se está ejecutando. No cambia el archivo. }
function EnUso(const Archivo: String): Boolean;
var
  Abierto: TFileStream;
begin
  Result := False;
  if not FileExists(Archivo) then
    Exit;
  try
    Abierto := TFileStream.Create(Archivo, fmOpenReadWrite or fmShareExclusive);
    Abierto.Free;
  except
    Result := True;
  end;
end;

function AlgunoEnUso(): Boolean;
var
  Carpeta: String;
begin
  Carpeta := ExpandConstant('{app}\');
  Result := EnUso(Carpeta + 'sharedesktop.exe')
    or EnUso(Carpeta + 'sharedesktop-host.exe')
    or EnUso(Carpeta + 'sharedesktop-receiver.exe');
end;

{ Devuelve si ya se puede seguir. En modo silencioso no pregunta: se detiene. }
function EsperarACerrar(): Boolean;
begin
  Result := not AlgunoEnUso();
  while not Result do
  begin
    if SuppressibleMsgBox('ShareDesktop está abierto. Ciérralo y pulsa Reintentar.' + #13#10 + #13#10 +
      'Si estás compartiendo tu pantalla, al cerrarlo se detiene.',
      mbError, MB_RETRYCANCEL, IDCANCEL) <> IDRETRY then
      Exit;
    Result := not AlgunoEnUso();
  end;
end;

function TieneWebView2(): Boolean;
var
  Numero: String;
begin
  Result := (RegQueryStringValue(HKLM32, 'SOFTWARE\' + WebView2, 'pv', Numero)
    or RegQueryStringValue(HKCU, 'Software\' + WebView2, 'pv', Numero))
    and (Numero <> '') and (Numero <> '0.0.0.0');
end;

function InitializeSetup(): Boolean;
var
  Codigo: Integer;
begin
  Result := True;
  if not TieneWebView2() then
    if SuppressibleMsgBox('A este equipo le falta WebView2, de Microsoft, y sin él ShareDesktop no abre.' + #13#10 + #13#10 +
      '¿Quieres abrir la página de Microsoft para descargarlo? La instalación continúa de todos modos.',
      mbConfirmation, MB_YESNO, IDNO) = IDYES then
      ShellExec('open', PaginaWebView2, '', '', SW_SHOWNORMAL, ewNoWait, Codigo);
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  Result := '';
  if not EsperarACerrar() then
    Result := 'ShareDesktop sigue abierto. No se ha cambiado nada.';
end;

function InitializeUninstall(): Boolean;
begin
  Result := EsperarACerrar();
end;
