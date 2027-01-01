; Supertonic TTS - single-file installer.
;
; Built by installer\build.ps1, which passes /DAppVersion. See installer\PLAN.md
; for the reasoning. Two rules are load-bearing:
;
;   1. PER-USER INSTALL, no admin. The app writes pronunciation.json,
;      clipboard.json, history.jsonl and friends NEXT TO app.py, and
;      /api/config reports that folder as `root`. Program Files is not
;      writable, so putting it there would mean changing what `root` means -
;      the one invariant that stops the word list being destroyed.
;
;   2. UNINSTALL REMOVES ONLY WHAT WAS INSTALLED. The word list, settings,
;      history and the ~1.7 GB model cache in %USERPROFILE%\.cache\supertonic3
;      were created at runtime, so Inno never touches them. Do not add a
;      [UninstallDelete] rule for them.

#ifndef AppVersion
  #define AppVersion "dev"
#endif

; A new product beside the old Python program: own id, own folder, own shortcuts.
#define AppName    "Supertonic Rust"
#define AppExe     "supertonic-window.exe"
#define AppExeDesc "Supertonic text to speech"

[Setup]
AppId={{C2D9B7E4-51A6-4F0D-8E33-9A7B60F41D28}
AppName={#AppName}
AppVersion={#AppVersion}
AppVerName={#AppName} {#AppVersion}
AppPublisher=Supertonic
DefaultDirName={localappdata}\Programs\Supertonic-Rust
DefaultGroupName={#AppName}
DisableProgramGroupPage=yes
; Per-user: no UAC prompt, and the install folder stays writable.
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
OutputDir=..\build
MinVersion=10.0
VersionInfoVersion={#AppVersion}
OutputBaseFilename=SupertonicRustSetup-{#AppVersion}
; The source is Apache-2.0, but this bundle carries espeak-ng and phonemizer,
; which are GPL-3.0 and are imported in-process. So the combined installer is
; GPL-3.0 and has to say so BEFORE anyone installs it. build.ps1 generates this
; file; it is not hand-kept.
LicenseFile=..\build\payload\licences\INSTALLER-LICENSE.txt
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
SetupIconFile=..\window\icon.ico
UninstallDisplayIcon={app}\{#AppExe}
; ~1 GB of small files unpacked; say so rather than surprising anyone.
DirExistsWarning=no
CloseApplications=yes
CloseApplicationsFilter=*.exe

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "Create a desktop shortcut"; GroupDescription: "Shortcuts:"
Name: "startup"; Description: "Start {#AppName} when I sign in to Windows"; GroupDescription: "Shortcuts:"; Flags: unchecked
; ffmpeg is a 73 MB download instead of 147 MB inside this installer. It buys
; exactly one feature - `atempo` in app._faster, which is speed above an
; engine's own model_speed_limit (1.5 for supertonic and kokoro, 1.0 for piper,
; which declares handles_speed=False). Declining it leaves a working app with
; one ceiling, not a broken one, and the Start-menu item below fetches it later.
Name: "ffmpeg"; Description: "Download ffmpeg (73 MB). Without it the top speed is 1.5x for Supertonic and Kokoro voices, and 1.0x for Piper voices."; GroupDescription: "Optional download:"

[InstallDelete]
; Version 0.9.0 still had the web page, the card and the hotkeys of the old Python program.
Type: filesandordirs; Name: "{app}\static"
Type: files; Name: "{app}\stretch.py"
Type: files; Name: "{app}\overlay.py"
Type: files; Name: "{app}\speak_clipboard.py"
Type: files; Name: "{app}\clipboard_rich.py"
Type: files; Name: "{app}\tabhook.py"

[Files]
; Everything build.ps1 assembled. The payload already excludes tests,
; scripts and the user's live state files.
Source: "..\build\payload\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs

[Icons]
Name: "{group}\{#AppName}"; Filename: "{app}\{#AppExe}"; WorkingDir: "{app}"; Comment: "{#AppExeDesc}"
Name: "{userstartup}\{#AppName}"; Filename: "{app}\{#AppExe}"; WorkingDir: "{app}"; Tasks: startup
; It only reads the old folder. cmd /k: the window stays, so the result can be read.
Name: "{group}\Copy settings from an old Supertonic"; Filename: "{cmd}"; \
  Parameters: "/k """"{app}\runtime\python.exe"" ""{app}\tools\import_settings.py"""""; \
  WorkingDir: "{app}"; Comment: "Settings, keys, word list and history of the old program"
; A declined or failed ffmpeg download must never be permanent.
Name: "{group}\Download or repair ffmpeg"; Filename: "powershell.exe"; \
  Parameters: "-NoProfile -ExecutionPolicy Bypass -File ""{app}\tools\fetch-ffmpeg.ps1"" -Force"; \
  WorkingDir: "{app}"; Comment: "Fetch the LGPL ffmpeg build used for speeds above the model's own limit"
Name: "{group}\Uninstall {#AppName}"; Filename: "{uninstallexe}"
Name: "{autodesktop}\{#AppName}"; Filename: "{app}\{#AppExe}"; WorkingDir: "{app}"; Tasks: desktopicon

[Run]
; Runs during install, before the app is offered. The script exits non-zero on
; a failed download and Inno does not check [Run] exit codes, which is exactly
; what is wanted: a missing ffmpeg is a missing feature, not a failed install.
Filename: "powershell.exe"; \
  Parameters: "-NoProfile -ExecutionPolicy Bypass -File ""{app}\tools\fetch-ffmpeg.ps1"""; \
  WorkingDir: "{app}"; StatusMsg: "Downloading ffmpeg (73 MB)..."; \
  Flags: runhidden waituntilterminated; Tasks: ffmpeg

Filename: "{app}\{#AppExe}"; Description: "Start {#AppName} now"; \
  Flags: nowait postinstall skipifsilent

[UninstallDelete]
; Only what Python writes beside the installed code. Never the files of the user.
Type: filesandordirs; Name: "{app}\runtime"
Type: filesandordirs; Name: "{app}\__pycache__"
Type: filesandordirs; Name: "{app}\engines\__pycache__"

[UninstallRun]
; Stop every program that runs from THIS folder. uninstall-stop.cmd compares the
; folder and not the name, so a copy in another folder keeps running.
Filename: "{app}\uninstall-stop.cmd"; Flags: runhidden waituntilterminated; RunOnceId: "stopsupertonic"

[Code]
// An upgrade over a RUNNING copy is the failure this stops. Restart Manager
// (CloseApplications above) cannot close a server that runs in a hidden
// console, so the user got a "file in use" dialog. On Ignore, the old server
// kept port 7860 while its files were replaced under it, /api/config answered
// 500, and the new server could not bind the port. The page then said
// "Startup failed at step: config" (seen 2026-09-26 with the af16ac5 build).
// So stop every process that runs out of THIS folder first, and wait for it,
// the same rule as uninstall-stop.cmd: match the executable path, never a
// bare process name, so a copy running from a development checkout survives.
function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  Dir, Cmd: String;
  Code: Integer;
begin
  Result := '';
  Dir := ExpandConstant('{app}');
  if not DirExists(Dir) then Exit;
  // An apostrophe in the folder name (C:\Users\O'Brien) would end the string.
  StringChangeEx(Dir, '''', '''''', True);
  Cmd := '-NoProfile -ExecutionPolicy Bypass -Command "' +
    '$d = ''' + Dir + '\''; ' +
    '$ids = @(Get-CimInstance Win32_Process | Where-Object { $_.ExecutablePath -and $_.ExecutablePath.StartsWith($d, [StringComparison]::OrdinalIgnoreCase) } | ForEach-Object { $_.ProcessId }); ' +
    'if ($ids) { Stop-Process -Id $ids -Force -EA SilentlyContinue; Wait-Process -Id $ids -Timeout 15 -EA SilentlyContinue }"';
  Exec('powershell.exe', Cmd, '', SW_HIDE, ewWaitUntilTerminated, Code);
end;
