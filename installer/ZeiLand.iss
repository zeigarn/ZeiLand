; ZEIGARN setup: ZeiLand plus, optionally, the PawnIO driver used for the CPU temperature.
; Built by build.ps1, which puts the program into out\app and fetches PawnIO's official setup to vendor\.

#ifndef AppVersion
  #define AppVersion "0.0.0"
#endif

[Setup]
AppId={{6E0B3C1D-8B7A-4F2E-9C35-2D4A7E1F9B60}
AppName=ZeiLand
AppVersion={#AppVersion}
AppVerName=ZeiLand {#AppVersion}
AppPublisher=ZEIGARN
DefaultDirName={autopf}\ZEIGARN\ZeiLand
DisableProgramGroupPage=yes
DisableDirPage=auto
OutputDir=out
OutputBaseFilename=ZEIGARN-Setup-{#AppVersion}
SetupIconFile=..\crates\app\res\zeiland.ico
UninstallDisplayIcon={app}\ZeiLand.exe
UninstallDisplayName=ZeiLand
VersionInfoCompany=ZEIGARN
VersionInfoProductName=ZeiLand
VersionInfoVersion={#AppVersion}
Compression=lzma2/max
SolidCompression=yes
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
PrivilegesRequired=admin
; Windows 10 of 2020: older ones lack functions the program is linked with.
MinVersion=10.0.19041
WizardStyle=modern
ShowLanguageDialog=no

; Turkish on a Turkish Windows, English everywhere else (the first entry is the fallback). Each comes with its
; terms to accept (summary, license, privacy note); a silent update doesn't show them again.
[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"; LicenseFile: "license-en.txt"
Name: "turkish"; MessagesFile: "compiler:Languages\Turkish.isl"; LicenseFile: "license-tr.txt"

[CustomMessages]
turkish.TaskPawnIO=CPU sıcaklığı için PawnIO sürücüsünü kur (açık kaynak, imzalı). Hile korumalı oyun oynuyorsan boş bırak; Ayarlar'dan da kurulur
english.TaskPawnIO=Install the PawnIO driver for the CPU temperature (open source, signed). Leave it off if you play games with anti-cheat; Settings can install it later
turkish.TaskPawnIONew=Eski PawnIO sürücüsünü yenile (FACEIT 2.1'den eskilerle açılmaz). Önce onu kullanan fan ve sıcaklık programlarını kapat
english.TaskPawnIONew=Renew the old PawnIO driver (FACEIT does not start with those before 2.1). First close the fan and temperature programs that use it
turkish.TaskAutostart=Windows ile başlat (oturum açılınca yönetici olarak, UAC sormadan)
english.TaskAutostart=Start with Windows (as administrator at sign-in, without a UAC prompt)
turkish.InstallingPawnIO=PawnIO sürücüsü kuruluyor...
english.InstallingPawnIO=Installing the PawnIO driver...
turkish.PawnIOFailed=PawnIO kurulamadı (kod %1). ZeiLand CPU sıcaklığı olmadan çalışır; sürücüyü daha sonra Ayarlar'dan kurabilirsin.
english.PawnIOFailed=PawnIO could not be installed (code %1). ZeiLand works without the CPU temperature; the driver can be installed later from Settings.
turkish.DoesNotRun=Bu sürüm bu bilgisayarda açılamadı (kod %1), önceki sürüm geri konuldu.
english.DoesNotRun=This version does not run on this computer (code %1); the one before was put back.
turkish.LaunchApp=ZeiLand'i şimdi başlat
english.LaunchApp=Launch ZeiLand now

[Tasks]
; Never ticked beforehand: a driver is nothing to come by unasked, and guards against cheats look at every one.
Name: "pawnio"; Description: "{cm:TaskPawnIO}"; Flags: unchecked; Check: not IsPawnIOInstalled
Name: "pawnionew"; Description: "{cm:TaskPawnIONew}"; Flags: unchecked; Check: IsPawnIOOld
Name: "autostart"; Description: "{cm:TaskAutostart}"

[Files]
Source: "out\app\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs
Source: "THIRD-PARTY-NOTICES.txt"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\LICENSE"; DestDir: "{app}"; DestName: "LICENSE.txt"; Flags: ignoreversion
Source: "..\assets\fonts\Zeigarn-FONT-LICENSE.txt"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\TRADEMARKS.md"; DestDir: "{app}"; DestName: "TRADEMARKS.txt"; Flags: ignoreversion
; out\app\BatteryHub: the unmodified official BatteryHub release (GPL-3.0), a separate program; see THIRD-PARTY-NOTICES.txt.
; Unmodified official PawnIO setup (GPL-2.0); run from the temp folder, never installed into {app}.
Source: "vendor\PawnIO_setup.exe"; DestDir: "{tmp}"; Flags: deleteafterinstall; Tasks: pawnio pawnionew

; What the first ZeiLand (up to 0.6, on .NET) brought along and this one does not need: its own files, by name.
[InstallDelete]
Type: files; Name: "{app}\*.dll"
Type: files; Name: "{app}\ZeiLand.deps.json"
Type: files; Name: "{app}\ZeiLand.runtimeconfig.json"
Type: files; Name: "{app}\createdump.exe"
Type: files; Name: "{app}\ZeiLand.pdb"
Type: files; Name: "{app}\Assets\island.ico"
Type: dirifempty; Name: "{app}\Assets"
Type: files; Name: "{app}\tr\*.resources.dll"
Type: dirifempty; Name: "{app}\tr"

[Icons]
Name: "{autoprograms}\ZeiLand"; Filename: "{app}\ZeiLand.exe"

[Run]
; The app writes the logon task itself (same definition as its own "start with Windows" switch).
Filename: "{app}\ZeiLand.exe"; Parameters: "--enable-autostart"; Flags: runhidden waituntilterminated; Tasks: autostart; Check: not WizardSilent
; Unticked: remove a task left by an earlier install, so the choice here is what happens at sign-in.
Filename: "{app}\ZeiLand.exe"; Parameters: "--disable-autostart"; Flags: runhidden waituntilterminated; Tasks: not autostart; Check: not WizardSilent
; (An update runs silently and leaves the sign-in as the switch in the program has it since.)
; With the logon task, starting it runs the island elevated straight away; otherwise the app asks itself.
Filename: "{sys}\schtasks.exe"; Parameters: "/Run /TN ""ZeiLand"""; Description: "{cm:LaunchApp}"; Flags: postinstall runhidden nowait; Check: StartsAtSignIn
Filename: "{app}\ZeiLand.exe"; Description: "{cm:LaunchApp}"; Flags: postinstall nowait runasoriginaluser; Check: not StartsAtSignIn

; The version before, and one that did not run here.
[UninstallDelete]
Type: files; Name: "{app}\ZeiLand.before.exe"
Type: files; Name: "{app}\ZeiLand.failed.exe"
Type: files; Name: "{app}\ZeiLand.failed.txt"

; Asked to end, it gives Windows' taskbar back itself. What still runs after that is stopped, and the taskbar is put back
; once more by hand: nobody may be left without one.
[UninstallRun]
Filename: "{app}\ZeiLand.exe"; Parameters: "--quit"; Flags: runhidden waituntilterminated; RunOnceId: "QuitApp"
Filename: "{sys}\taskkill.exe"; Parameters: "/IM ZeiLand.exe /F"; Flags: runhidden waituntilterminated; RunOnceId: "StopApp"
Filename: "{app}\ZeiLand.exe"; Parameters: "--restore"; Flags: runhidden waituntilterminated; RunOnceId: "RestoreTaskbar"
Filename: "{app}\ZeiLand.exe"; Parameters: "--disable-autostart"; Flags: runhidden waituntilterminated; RunOnceId: "RemoveLogonTask"

[Code]
var
  RestartNeeded: Boolean;

function IsPawnIOInstalled: Boolean;
begin
  Result := RegKeyExists(HKLM, 'SYSTEM\CurrentControlSet\Services\PawnIO');
end;

{ Older than the one that comes with this setup; another program brought it. }
function IsPawnIOOld: Boolean;
var
  Version: String;
  Packed: Int64;
begin
  Result := IsPawnIOInstalled and
    (RegQueryStringValue(HKLM64, 'SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\PawnIO', 'DisplayVersion', Version) or
     RegQueryStringValue(HKLM32, 'SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\PawnIO', 'DisplayVersion', Version)) and
    StrToVersion(Version, Packed) and (ComparePackedVersion(Packed, PackVersionComponents(2, 2, 0, 0)) < 0);
end;

{ The task is there: made just now, or by the switch in the program. }
function StartsAtSignIn: Boolean;
var
  Code: Integer;
begin
  Result := Exec(ExpandConstant('{sys}\schtasks.exe'), '/Query /TN "ZeiLand"', '', SW_HIDE, ewWaitUntilTerminated, Code) and (Code = 0);
end;

{ A running copy (possibly elevated) locks its files; stop it before copying the new ones. Asked first, so that it gives
  Windows' taskbar back; the first ZeiLand does not know the question and would start instead. }
function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  Code: Integer;
  Old, Version: String;
  Asks: Boolean;
begin
  Old := ExpandConstant('{app}\ZeiLand.exe');
  Asks := GetVersionNumbersString(Old, Version) and (Copy(Version, 1, 2) <> '0.');
  if Asks then
    Exec(Old, '--quit', '', SW_HIDE, ewWaitUntilTerminated, Code);
  Exec(ExpandConstant('{sys}\taskkill.exe'), '/IM ZeiLand.exe /F', '', SW_HIDE, ewWaitUntilTerminated, Code);
  if Asks then
  begin
    Exec(Old, '--restore', '', SW_HIDE, ewWaitUntilTerminated, Code);
    { Kept in case the new one does not run here. }
    if Version <> '{#AppVersion}.0' then
      CopyFile(Old, ExpandConstant('{app}\ZeiLand.before.exe'), False);
  end;
  Result := '';
end;

procedure CurStepChanged(CurStep: TSetupStep);
var
  Code: Integer;
  New, Old: String;
begin
  New := ExpandConstant('{app}\ZeiLand.exe');
  Old := ExpandConstant('{app}\ZeiLand.before.exe');
  if (CurStep = ssPostInstall) and FileExists(Old) then
  begin
    Code := -1;
    if not Exec(New, '--check', '', SW_HIDE, ewWaitUntilTerminated, Code) or (Code <> 0) then
    begin
      DeleteFile(New);
      if RenameFile(Old, New) then
      begin
        { The one before reads this and does not fetch the same version again and again. }
        SaveStringToFile(ExpandConstant('{app}\ZeiLand.failed.txt'), '{#AppVersion}', False);
        SuppressibleMsgBox(FmtMessage(CustomMessage('DoesNotRun'), [IntToStr(Code)]), mbError, MB_OK, IDOK);
      end;
    end;
  end;
  if (CurStep = ssPostInstall) and (WizardIsTaskSelected('pawnio') or WizardIsTaskSelected('pawnionew')) and not WizardSilent then
  begin
    WizardForm.StatusLabel.Caption := CustomMessage('InstallingPawnIO');
    { 3010: installed, Windows wants a restart before the driver can load. }
    if not Exec(ExpandConstant('{tmp}\PawnIO_setup.exe'), '-install -silent', '', SW_HIDE, ewWaitUntilTerminated, Code)
       or ((Code <> 0) and (Code <> 3010)) then
      SuppressibleMsgBox(FmtMessage(CustomMessage('PawnIOFailed'), [IntToStr(Code)]), mbInformation, MB_OK, IDOK)
    else if Code = 3010 then
      RestartNeeded := True;
  end;
end;

function NeedRestart: Boolean;
begin
  Result := RestartNeeded;
end;
