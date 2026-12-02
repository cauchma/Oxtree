; Installeur Windows d'Oxtree (Inno Setup 6). Ne pas compiler à la main :
; scripts/installer.sh prépare d'abord target\release\oxtree.exe,
; target\installer\oxtree.ico et target\installer\version.iss.

#include "..\target\installer\version.iss"
#define AppName "Oxtree"
#define AppExe "oxtree.exe"

[Setup]
; Identifiant fixe : une nouvelle version remplace l'installation existante.
AppId={{3A1E891E-D1E5-44B4-B832-5218783D4277}
AppName={#AppName}
AppVersion={#AppVersion}
AppVerName={#AppName} {#AppVersion}
DefaultDirName={autopf}\{#AppName}
DefaultGroupName={#AppName}
DisableProgramGroupPage=yes
; Pour l'utilisateur courant, sans droits administrateur ; « pour tous » reste proposé.
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
; PATH et menu contextuel : Windows est prévenu à la fin.
ChangesEnvironment=yes
ChangesAssociations=yes
OutputDir=..\target\installer
OutputBaseFilename=oxtree-{#AppVersion}-x64-setup
SetupIconFile=..\target\installer\oxtree.ico
UninstallDisplayIcon={app}\oxtree.ico
UninstallDisplayName={#AppName}
WizardStyle=modern
Compression=lzma2/max
SolidCompression=yes
ShowLanguageDialog=auto

[Languages]
Name: "fr"; MessagesFile: "compiler:Languages\French.isl"
Name: "en"; MessagesFile: "compiler:Default.isl"

[CustomMessages]
fr.Integration=Intégration à Windows :
en.Integration=Windows integration:
fr.ContextMenu=« Ouvrir dans Oxtree » au clic droit sur un dossier
en.ContextMenu="Open in Oxtree" when right-clicking a folder
fr.AddToPath=Commande « oxtree » dans les terminaux (ajout au PATH)
en.AddToPath="oxtree" command in terminals (added to the PATH)
fr.OpenIn=Ouvrir dans Oxtree
en.OpenIn=Open in Oxtree

[Tasks]
Name: "contextmenu"; Description: "{cm:ContextMenu}"; GroupDescription: "{cm:Integration}"
Name: "addtopath"; Description: "{cm:AddToPath}"; GroupDescription: "{cm:Integration}"
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
Source: "..\target\release\{#AppExe}"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\target\installer\oxtree.ico"; DestDir: "{app}"; Flags: ignoreversion
; Licence d'Oxtree (GPLv3) et polices embarquées dans oxtree.exe.
Source: "..\LICENSE"; DestDir: "{app}\licences"; DestName: "Oxtree-GPLv3.txt"; Flags: ignoreversion
Source: "..\assets\fonts\JetBrainsMono-OFL.txt"; DestDir: "{app}\licences"; Flags: ignoreversion
Source: "..\assets\fonts\Inter-LICENSE.txt"; DestDir: "{app}\licences"; Flags: ignoreversion

[Icons]
; Lancé hors d'un dépôt, Oxtree rouvre le dernier dépôt ouvert.
Name: "{autoprograms}\{#AppName}"; Filename: "{app}\{#AppExe}"; WorkingDir: "{app}"; IconFilename: "{app}\oxtree.ico"
Name: "{autodesktop}\{#AppName}"; Filename: "{app}\{#AppExe}"; WorkingDir: "{app}"; IconFilename: "{app}\oxtree.ico"; Tasks: desktopicon

[Registry]
; Clic droit sur un dossier, et sur le fond d'un dossier ouvert.
; Windows 11 : dans « Afficher d'autres options » (Maj+F10).
Root: HKA; Subkey: "Software\Classes\Directory\shell\Oxtree"; ValueType: string; ValueName: ""; ValueData: "{cm:OpenIn}"; Flags: uninsdeletekey; Tasks: contextmenu
Root: HKA; Subkey: "Software\Classes\Directory\shell\Oxtree"; ValueType: string; ValueName: "Icon"; ValueData: "{app}\oxtree.ico"; Tasks: contextmenu
Root: HKA; Subkey: "Software\Classes\Directory\shell\Oxtree\command"; ValueType: string; ValueName: ""; ValueData: """{app}\{#AppExe}"" ""%V"""; Tasks: contextmenu
Root: HKA; Subkey: "Software\Classes\Directory\Background\shell\Oxtree"; ValueType: string; ValueName: ""; ValueData: "{cm:OpenIn}"; Flags: uninsdeletekey; Tasks: contextmenu
Root: HKA; Subkey: "Software\Classes\Directory\Background\shell\Oxtree"; ValueType: string; ValueName: "Icon"; ValueData: "{app}\oxtree.ico"; Tasks: contextmenu
Root: HKA; Subkey: "Software\Classes\Directory\Background\shell\Oxtree\command"; ValueType: string; ValueName: ""; ValueData: """{app}\{#AppExe}"" ""%V"""; Tasks: contextmenu

[Run]
Filename: "{app}\{#AppExe}"; Description: "{cm:LaunchProgram,{#AppName}}"; WorkingDir: "{app}"; Flags: nowait postinstall skipifsilent

[Code]
// PATH de l'utilisateur, ou de la machine pour une installation « pour tous ».
function EnvRoot: Integer;
begin
  if IsAdminInstallMode then
    Result := HKEY_LOCAL_MACHINE
  else
    Result := HKEY_CURRENT_USER;
end;

function EnvKey: String;
begin
  if IsAdminInstallMode then
    Result := 'SYSTEM\CurrentControlSet\Control\Session Manager\Environment'
  else
    Result := 'Environment';
end;

// Position du dossier dans la liste « a;b;c » (0 : absent), casse ignorée.
function PathIndex(Paths, Dir: String): Integer;
begin
  Result := Pos(';' + Uppercase(Dir) + ';', ';' + Uppercase(Paths) + ';');
end;

procedure AddToPath;
var
  Paths, Dir: String;
begin
  Dir := ExpandConstant('{app}');
  if not RegQueryStringValue(EnvRoot, EnvKey, 'Path', Paths) then
    Paths := '';
  if PathIndex(Paths, Dir) > 0 then
    Exit;
  if (Paths <> '') and (Paths[Length(Paths)] <> ';') then
    Paths := Paths + ';';
  RegWriteExpandStringValue(EnvRoot, EnvKey, 'Path', Paths + Dir);
end;

procedure RemoveFromPath;
var
  Paths, Dir: String;
  P: Integer;
begin
  Dir := ExpandConstant('{app}');
  if not RegQueryStringValue(EnvRoot, EnvKey, 'Path', Paths) then
    Exit;
  P := PathIndex(Paths, Dir);
  if P = 0 then
    Exit;
  // P désigne le « ; » ajouté devant : le dossier commence en P dans Paths.
  if P = 1 then
    Delete(Paths, 1, Length(Dir) + 1)
  else
    Delete(Paths, P - 1, Length(Dir) + 1);
  RegWriteExpandStringValue(EnvRoot, EnvKey, 'Path', Paths);
end;

procedure CurStepChanged(CurStep: TSetupStep);
begin
  if (CurStep = ssPostInstall) and WizardIsTaskSelected('addtopath') then
    AddToPath;
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  if CurUninstallStep = usPostUninstall then
    RemoveFromPath;
end;
