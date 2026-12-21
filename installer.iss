; Inno Setup Script for LanMesh Windows Release
; Automatically compiled by build.ps1 / build.bat

#ifndef MyAppVersion
#define MyAppVersion "0.1.1"
#endif

#ifndef AppDistDir
#define AppDistDir "dist\portable"
#endif

#ifndef AppOutputDir
#define AppOutputDir "dist"
#endif

#ifndef AppOutputName
#define AppOutputName "LanMesh-Setup-" + MyAppVersion
#endif

#define MyAppName "LanMesh"
#define MyAppPublisher "LanMesh Team"
#define MyAppURL "https://github.com/lanmesh"
#define MyAppExeName "LanMesh.exe"
#define DaemonExeName "lan-mesh-daemon.exe"

[Setup]
AppId={{8B2D5D9A-24E6-4A73-A3B9-8F7533B1069A}
AppName={cm:MyAppDisplayName}
AppVersion={#MyAppVersion}
AppPublisher={#MyAppPublisher}
AppPublisherURL={#MyAppURL}
AppSupportURL={#MyAppURL}
AppUpdatesURL={#MyAppURL}
VersionInfoDescription={#MyAppName}
VersionInfoProductName={#MyAppName}

; 安装到系统 Program Files 目录
DefaultDirName={autopf}\{#MyAppName}
DefaultGroupName={cm:MyAppDisplayName}
DisableProgramGroupPage=yes

; 需要管理员权限执行安装（修改防火墙、注册到系统程序目录）
PrivilegesRequired=admin
UsedUserAreasWarning=no
ArchitecturesInstallIn64BitMode=x64compatible

OutputDir={#AppOutputDir}
OutputBaseFilename={#AppOutputName}
SetupIconFile=apps\tauri\src-tauri\icons\icon.ico
UninstallDisplayIcon={app}\{#MyAppExeName}

Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern

; 安装时如果程序正在运行，自动提示关闭
CloseApplications=yes
; 确保安装选项默认按脚本预设高亮勾选（开机自启、桌面图标、专用网络切换默认全选中，忽略旧版本记录）
UsePreviousTasks=no

[Languages]
Name: "chinesesimp"; MessagesFile: "compiler:Languages\ChineseSimplified.isl"
Name: "en"; MessagesFile: "compiler:Default.isl"

[CustomMessages]
chinesesimp.MyAppDisplayName=蓝脉 (LanMesh)
chinesesimp.ShortcutName=蓝脉
chinesesimp.TaskAutoStart=开机自动启动 蓝脉 (局域网常驻协同)
chinesesimp.TaskPrivateNet=将当前局域网切换为“专用网络”（推荐，确保局域网设备互发现畅通）
chinesesimp.LaunchProgram=启动 蓝脉

en.MyAppDisplayName=LanMesh
en.ShortcutName=LanMesh
en.TaskAutoStart=Start LanMesh automatically on boot
en.TaskPrivateNet=Set current LAN connection to Private network (recommended for LAN device discovery)
en.LaunchProgram=Launch LanMesh

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"
Name: "autostart"; Description: "{cm:TaskAutoStart}"; GroupDescription: "系统选项:"
Name: "private_net"; Description: "{cm:TaskPrivateNet}"; GroupDescription: "系统选项:"

[Registry]
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "LanMesh"; ValueData: """{app}\{#MyAppExeName}"""; Tasks: autostart; Flags: uninsdeletevalue

[Files]
; 打包构建好的分发目录下的所有文件及子文件夹，排除冗余版本号副 exe，安装目录只保留唯一标准 LanMesh.exe
Source: "{#AppDistDir}\*"; DestDir: "{app}"; Excludes: "\LanMesh-[0-9]*.exe"; Flags: ignoreversion recursesubdirs createallsubdirs

[Icons]
Name: "{autoprograms}\{cm:ShortcutName}"; Filename: "{app}\{#MyAppExeName}"
Name: "{autoprograms}\{cm:UninstallProgram,{cm:ShortcutName}}"; Filename: "{uninstallexe}"
Name: "{autodesktop}\{cm:ShortcutName}"; Filename: "{app}\{#MyAppExeName}"; Tasks: desktopicon

[Run]
; 1. 自动为 lan-mesh-daemon 和 LanMesh 主程序添加防火墙入站放行规则，强制 profile=any（同时覆盖专有网络与公用网络），彻底避免用户被阻断或弹出误导性系统窗口
Filename: "netsh.exe"; Parameters: "advfirewall firewall delete rule name=""LanMesh Daemon"""; Flags: runhidden
Filename: "netsh.exe"; Parameters: "advfirewall firewall delete rule name=""LanMesh Desktop"""; Flags: runhidden
Filename: "netsh.exe"; Parameters: "advfirewall firewall add rule name=""LanMesh Daemon"" dir=in action=allow program=""{app}\{#DaemonExeName}"" profile=any enable=yes"; Flags: runhidden
Filename: "netsh.exe"; Parameters: "advfirewall firewall add rule name=""LanMesh Desktop"" dir=in action=allow program=""{app}\{#MyAppExeName}"" profile=any enable=yes"; Flags: runhidden

; 2. 按需将当前物理局域网连接从“公用网络”切换为“专用网络”
Filename: "powershell.exe"; Parameters: "-NoProfile -ExecutionPolicy Bypass -WindowStyle Hidden -Command ""Get-NetConnectionProfile | Where-Object {{ $_.NetworkCategory -eq 'Public' -and $_.InterfaceAlias -notmatch 'Meta|Clash|Tailscale|ZeroTier|vEthernet|WSL|VPN|TUN' } | ForEach-Object {{ Set-NetConnectionProfile -InterfaceIndex $_.InterfaceIndex -NetworkCategory Private }"""; Tasks: private_net; Flags: runhidden

; 3. 安装完成后启动主程序（重要：runasoriginaluser 确保以当前登录用户权限运行，避免窗口拖拽文件失效）
Filename: "{app}\{#MyAppExeName}"; Description: "{cm:LaunchProgram}"; Flags: nowait postinstall skipifsilent runasoriginaluser

[UninstallRun]
; 卸载时清理防火墙规则
Filename: "netsh.exe"; Parameters: "advfirewall firewall delete rule name=""LanMesh Daemon"""; Flags: runhidden; RunOnceId: "DelLanMeshDaemonFwRule"
Filename: "netsh.exe"; Parameters: "advfirewall firewall delete rule name=""LanMesh Desktop"""; Flags: runhidden; RunOnceId: "DelLanMeshDesktopFwRule"


