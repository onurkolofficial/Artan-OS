<#
.SYNOPSIS
    Builds the Artan OS bootloader, kernel, and Ring 3 user-space apps, stages
    the native Artan OS filesystem hierarchy + assets into a persistent 64 MiB
    MBR+FAT16 disk image (`build\artan-disk.img`), and optionally launches QEMU.

.DESCRIPTION
    1. Compiles `artan-boot` (x86_64-unknown-uefi).
    2. Compiles `artan-kernel` (x86_64-unknown-none, higher-half) using `kernel/.cargo/config.toml`.
    3. Compiles all standalone Ring 3 `.artapp` GUI apps, Setup Wizard (`installer`), and CLI apps (`apps/artan_cli`) using `sdk/libartan`.
    4. Stages `/Boot`, `/Artan`, `/Data`, and `/System` (including branding, wallpapers, fonts, and sample `.artapp` installer),
       preserving existing persistent user files from `build\artan-disk.img` unless `-ResetDisk` is given.
    5. Builds `build\artan-disk.img` (64 MiB MBR + VFAT FAT16) and boots QEMU when `-Run` or `-BootOnly` is passed.
#>
param(
    [switch]$Release,
    [switch]$Run,
    [switch]$ResetDisk,
    [switch]$BootOnly,
    [switch]$Iso,
    [switch]$SoftwareTcg,
    [string]$Memory = "4G",
    [int]$Cpus = 6
)

$ErrorActionPreference = "Stop"

$RootDir = Split-Path -Parent $PSScriptRoot
Set-Location $RootDir

$CargoBin = Join-Path $env:USERPROFILE ".cargo\bin"
if ((Test-Path $CargoBin) -and ($env:Path -notlike "*$CargoBin*")) {
    $env:Path = "$CargoBin;$env:Path"
}
$QemuDir = "C:\Program Files\qemu"
if ((Test-Path $QemuDir) -and ($env:Path -notlike "*$QemuDir*")) {
    $env:Path = "$QemuDir;$env:Path"
}

$DiskImgPath = Join-Path $RootDir "build\artan-disk.img"
$IsoImgPath  = Join-Path $RootDir "build\artan-os.iso"

if (-not $BootOnly) {
    $ProfileDir = if ($Release) { "release" } else { "debug" }

    function Invoke-CargoBuild {
        param(
            [string]$Label,
            [string]$WorkDir,
            [string]$TargetTriple,
            [string]$TargetOutDir,
            [string]$Package = ""
        )

        Write-Host "[Artan OS] Building $Label ($TargetTriple, $ProfileDir)..." -ForegroundColor Cyan
        Push-Location $WorkDir
        try {
            $argsList = @("build", "--target", $TargetTriple, "--target-dir", $TargetOutDir)
            if ($Package -ne "") {
                $argsList += @("-p", $Package)
            }
            if ($Release) {
                $argsList += "--release"
            }
            & cargo @argsList
            if ($LASTEXITCODE -ne 0) {
                throw "Build failed for $Label."
            }
        } finally {
            Pop-Location
        }
    }

    $MainTargetDir = Join-Path $RootDir "target"
    $UserTargetDir = Join-Path $RootDir "target\user"

    # 1. Build custom UEFI bootloader, 64-bit higher-half kernel, and Ring 3 `.artapp` applications.
    Invoke-CargoBuild -Label "artan-boot"   -WorkDir $RootDir                       -TargetTriple "x86_64-unknown-uefi" -TargetOutDir $MainTargetDir -Package "artan-boot"
    Invoke-CargoBuild -Label "artan-kernel" -WorkDir (Join-Path $RootDir "kernel") -TargetTriple "x86_64-unknown-none" -TargetOutDir $MainTargetDir

    $StandaloneApps = @(
        @{ Dir = "apps\artan_calculator";  Bin = "calculator";  Dest = "Artan\Apps\calculator.artapp"  },
        @{ Dir = "apps\artan_uikit";       Bin = "uikit";       Dest = "System\Apps\uikit.artapp"      },
        @{ Dir = "apps\artan_monitor";     Bin = "monitor";     Dest = "System\Apps\monitor.artapp"    },
        @{ Dir = "apps\artan_devices";     Bin = "devices";     Dest = "System\Apps\devices.artapp"    },
        @{ Dir = "apps\artan_filemanager"; Bin = "filemanager"; Dest = "System\Apps\filemanager.artapp"},
        @{ Dir = "apps\artan_settings";    Bin = "settings";    Dest = "System\Apps\settings.artapp"   },
        @{ Dir = "apps\artan_terminal";    Bin = "terminal";    Dest = "System\Apps\terminal.artapp"   },
        @{ Dir = "apps\artan_installer";   Bin = "installer";   Dest = "System\Apps\installer.artapp"  }
    )
    foreach ($app in $StandaloneApps) {
        $appDir = Join-Path $RootDir $app.Dir
        if (Test-Path (Join-Path $appDir "Cargo.toml")) {
            Invoke-CargoBuild -Label ("artan-" + $app.Bin) -WorkDir $appDir -TargetTriple "x86_64-unknown-none" -TargetOutDir $UserTargetDir
        }
    }
    $CliDir = Join-Path $RootDir "apps\artan_cli"
    if (Test-Path (Join-Path $CliDir "Cargo.toml")) {
        Invoke-CargoBuild -Label "artan-cli" -WorkDir $CliDir -TargetTriple "x86_64-unknown-none" -TargetOutDir $UserTargetDir
    }

    # 2. Clean and stage the native Artan OS directory structure inside `build/esp`.
    $EspRoot = Join-Path $RootDir "build\esp"
    if (Test-Path $EspRoot) {
        Remove-Item -Recurse -Force $EspRoot
    }

    $ArtanDirs = @(
        "EFI\BOOT",
        "Boot",
        "Artan\Users",
        "Artan\Users\artan\Desktop",
        "Artan\Users\artan\Documents",
        "Artan\Users\artan\Downloads",
        "Artan\Users\artan\Pictures",
        "Artan\Users\guest\Desktop",
        "Artan\Users\guest\Documents",
        "Artan\Users\guest\Downloads",
        "Artan\Users\guest\Pictures",
        "Artan\Apps",
        "Data\Apps",
        "Data\Logs\System",
        "Data\System",
        "Data\Temp",
        "System\ui\Themes",
        "System\ui\Icons",
        "System\ui\Cursors",
        "System\ui\Images",
        "System\ui\Wallpapers",
        "System\Apps",
        "System\Drivers",
        "System\Fonts",
        "System\Languages",
        "System\Logs"
    )

    foreach ($rel in $ArtanDirs) {
        New-Item -ItemType Directory -Force -Path (Join-Path $EspRoot $rel) | Out-Null
    }

    # Compile C# disk image, ISO9660 El Torito & .artapp packager helpers (content-hashed names avoid stale types in long-lived PowerShell sessions).
    $csPath = Join-Path $PSScriptRoot "FatDiskBuilder.cs"
    $fbHash = (Get-FileHash -Path $csPath -Algorithm SHA256).Hash.Substring(0, 8)
    $FatBuilderTypeName = "FatDiskBuilder_$fbHash"
    if (-not ($FatBuilderTypeName -as [type])) {
        $fbSrc = [System.IO.File]::ReadAllText($csPath) -replace "public static class FatDiskBuilder\b", "public static class $FatBuilderTypeName"
        Add-Type -TypeDefinition $fbSrc
    }
    $FatBuilderType = $FatBuilderTypeName -as [type]

    $isoCsPath = Join-Path $PSScriptRoot "IsoImageBuilder.cs"
    $isoHash = (Get-FileHash -Path $isoCsPath -Algorithm SHA256).Hash.Substring(0, 8)
    $IsoBuilderTypeName = "IsoImageBuilder_$isoHash"
    if (-not ($IsoBuilderTypeName -as [type])) {
        $isoSrc = [System.IO.File]::ReadAllText($isoCsPath) -replace "public static class IsoImageBuilder\b", "public static class $IsoBuilderTypeName"
        Add-Type -TypeDefinition $isoSrc
    }
    $IsoBuilderType = $IsoBuilderTypeName -as [type]

    $apPath = Join-Path $PSScriptRoot "ArtAppPacker.cs"
    $apHash = (Get-FileHash -Path $apPath -Algorithm SHA256).Hash.Substring(0, 8)
    $PackerTypeName = "ArtAppPacker_$apHash"
    if (-not ($PackerTypeName -as [type])) {
        $apSrc = [System.IO.File]::ReadAllText($apPath) -replace "public static class ArtAppPacker\b", "public static class $PackerTypeName"
        Add-Type -TypeDefinition $apSrc
    }
    $PackerType = $PackerTypeName -as [type]

    # Preserve persistent user/data files from existing `artan-disk.img` unless `-ResetDisk` is requested.
    $PreservedCount = 0
    if ((Test-Path $DiskImgPath) -and (-not $ResetDisk)) {
        $PreservedCount = $FatBuilderType::PreserveSubtrees(
            $DiskImgPath,
            $EspRoot,
            @("Artan/Users", "Data/Apps", "Data/Artan", "Data/Logs", "Data/System", "System/Logs")
        )
    }

    # Migrate legacy directory layouts cleanly into the canonical hierarchy:
    #   - `/Data/Apps/{app.id}/*` (app settings, history, state, locales)
    #   - `/Data/Logs/System/crash*` & `/Data/Logs/{app.id}/log.txt`
    #   - `/Artan/Users/<user>/{Desktop,Documents,Downloads,Pictures}` + English default accounts
    $LegacyArtanData = Join-Path $EspRoot "Data\Artan"
    if (Test-Path $LegacyArtanData) {
        $LegacyAppsDir = Join-Path $LegacyArtanData "apps"
        if (Test-Path $LegacyAppsDir) {
            Get-ChildItem -Path $LegacyAppsDir -File | ForEach-Object {
                if ($_.Extension -ieq ".cfg") {
                    $appId = $_.BaseName
                    $dstDir = Join-Path $EspRoot "Data\Apps\$appId"
                    New-Item -ItemType Directory -Force -Path $dstDir | Out-Null
                    $dstFile = Join-Path $dstDir "settings.cfg"
                    if (-not (Test-Path $dstFile)) { Copy-Item -Force $_.FullName $dstFile }
                } elseif ($_.Name -ieq "calculator.history") {
                    $dstDir = Join-Path $EspRoot "Data\Apps\artan.calculator"
                    New-Item -ItemType Directory -Force -Path $dstDir | Out-Null
                    $dstFile = Join-Path $dstDir "history.dat"
                    if (-not (Test-Path $dstFile)) { Copy-Item -Force $_.FullName $dstFile }
                }
            }
        }
        Get-ChildItem -Path $LegacyArtanData -File -Filter "*.state" | ForEach-Object {
            $stem = $_.BaseName.ToLowerInvariant()
            if ($stem -ne "explorer") {
                $targetAppId = if ($stem -eq "filemanager") { "artan.filemanager" }
                               elseif ($stem -eq "terminal") { "artan.terminal" }
                               elseif ($stem.StartsWith("artan.")) { $stem }
                               else { "artan.$stem" }
                $dstDir = Join-Path $EspRoot "Data\Apps\$targetAppId"
                New-Item -ItemType Directory -Force -Path $dstDir | Out-Null
                $dstFile = Join-Path $dstDir $_.Name
                if (-not (Test-Path $dstFile)) { Copy-Item -Force $_.FullName $dstFile }
            }
        }
        $LegacyDesktopIcons = Join-Path $LegacyArtanData "desktop_icons.cfg"
        $NewDesktopIcons = Join-Path $EspRoot "Data\System\desktop_icons.cfg"
        if ((Test-Path $LegacyDesktopIcons) -and (-not (Test-Path $NewDesktopIcons))) {
            Copy-Item -Force $LegacyDesktopIcons $NewDesktopIcons
        }
        Remove-Item -Recurse -Force $LegacyArtanData -ErrorAction SilentlyContinue
    }

    $LegacyCrashesDir = Join-Path $EspRoot "Data\Logs\crashes"
    $SystemLogsDir = Join-Path $EspRoot "Data\Logs\System"
    New-Item -ItemType Directory -Force -Path $SystemLogsDir | Out-Null
    if (Test-Path $LegacyCrashesDir) {
        Get-ChildItem -Path $LegacyCrashesDir -File | ForEach-Object {
            $dst = Join-Path $SystemLogsDir $_.Name
            if (-not (Test-Path $dst)) { Move-Item -Force $_.FullName $dst }
        }
        Remove-Item -Recurse -Force $LegacyCrashesDir -ErrorAction SilentlyContinue
    }
    $LegacyUpdateLog = Join-Path $EspRoot "Data\Logs\last_update.log"
    if (Test-Path $LegacyUpdateLog) {
        $dst = Join-Path $SystemLogsDir "last_update.log"
        if (-not (Test-Path $dst)) { Move-Item -Force $LegacyUpdateLog $dst } else { Remove-Item -Force $LegacyUpdateLog }
    }

    $LegacyGuestDir = Join-Path $EspRoot "Artan\Users\misafir"
    $GuestDir = Join-Path $EspRoot "Artan\Users\guest"
    if (Test-Path $LegacyGuestDir) {
        New-Item -ItemType Directory -Force -Path $GuestDir | Out-Null
        Get-ChildItem -Path $LegacyGuestDir -Force | ForEach-Object {
            $dst = Join-Path $GuestDir $_.Name
            if (-not (Test-Path $dst)) { Move-Item -Force $_.FullName $dst }
        }
        Remove-Item -Recurse -Force $LegacyGuestDir -ErrorAction SilentlyContinue
    }
    Get-ChildItem -Path (Join-Path $EspRoot "Artan\Users") -Directory | ForEach-Object {
        foreach ($sub in @("Desktop", "Documents", "Downloads", "Pictures")) {
            New-Item -ItemType Directory -Force -Path (Join-Path $_.FullName $sub) | Out-Null
        }
    }
    $UsersCfgFile = Join-Path $EspRoot "Data\System\users.cfg"
    if (Test-Path $UsersCfgFile) {
        $uLines = Get-Content -Path $UsersCfgFile -Encoding UTF8
        $newLines = New-Object System.Collections.Generic.List[string]
        $seenUsers = @{}
        foreach ($ln in $uLines) {
            $t = $ln.Trim()
            if ($t -eq "") { continue }
            $parts = $t.Split(":")
            if ($parts.Length -eq 4) {
                $un = $parts[0]
                $dn = $parts[1]
                if ($un -ieq "artan" -and ($dn -ieq "Artan Yonetici" -or $dn -eq "Artan Yönetici")) {
                    $dn = "Artan Admin"
                } elseif ($un -ieq "misafir") {
                    $un = "guest"
                    $dn = "Guest User"
                } elseif ($dn -ieq "Misafir Kullanici" -or $dn -eq "Misafir Kullanıcı") {
                    $dn = "Guest User"
                }
                if (-not $seenUsers.ContainsKey($un.ToLowerInvariant())) {
                    $seenUsers[$un.ToLowerInvariant()] = $true
                    $newLines.Add("$un`:$dn`:$($parts[2]):$($parts[3])")
                }
            }
        }
        if ($newLines.Count -gt 0) {
            [System.IO.File]::WriteAllText($UsersCfgFile, (($newLines -join "`n") + "`n"))
        }
    }

    # Stage UEFI hardware bootstrap binary and `/Boot/kernel.elf`.
    $BootEfiSrc   = Join-Path $MainTargetDir "x86_64-unknown-uefi\$ProfileDir\artan-boot.efi"
    $KernelElfSrc = Join-Path $MainTargetDir "x86_64-unknown-none\$ProfileDir\artan-kernel"

    Copy-Item -Force $BootEfiSrc   (Join-Path $EspRoot "EFI\BOOT\BOOTX64.EFI")
    Copy-Item -Force $KernelElfSrc (Join-Path $EspRoot "Boot\kernel.elf")

    # Stage Ring 3 native `.artapp` application & CLI packages (CRC32-verified with manifest, PNG icon, and optional `.artloc` locales).
    $UserBinDir = Join-Path $UserTargetDir "x86_64-unknown-none\$ProfileDir"
    foreach ($app in $StandaloneApps) {
        $elfPath = Join-Path $UserBinDir $app.Bin
        if (Test-Path $elfPath) {
            $appDir = Join-Path $RootDir $app.Dir
            $iconPath = Join-Path $appDir "assets\icon.png"
            if (-not (Test-Path $iconPath)) { $iconPath = "" }
            $localesDir = Join-Path $appDir "locales"
            if (-not (Test-Path $localesDir)) { $localesDir = "" }
            $outBytes = $PackerType::Pack(
                (Join-Path $appDir "app.manifest"),
                $elfPath,
                $iconPath,
                $localesDir,
                (Join-Path $EspRoot $app.Dest)
            )
            $locTag = if ($localesDir -ne "") { " [+locales]" } else { "" }
            Write-Host "[Artan OS] Packed /$($app.Dest.Replace('\','/')) ($outBytes B)$locTag" -ForegroundColor Green
        }
    }

    # Pack CLI & diagnostic Ring 3 utilities from `apps/artan_cli` into native `.artapp` containers.
    $CliPackages = @(
        @{ Bin = "note";      Dest = "Artan\Apps\note.artapp";      Icon = "apps\artan_cli\assets\note.png" },
        @{ Bin = "crashtest"; Dest = "Artan\Apps\crashtest.artapp"; Icon = "" },
        @{ Bin = "sysinfo";   Dest = "System\Apps\sysinfo.artapp";  Icon = "" },
        @{ Bin = "listdir";   Dest = "System\Apps\listdir.artapp";  Icon = "" }
    )
    foreach ($cli in $CliPackages) {
        $elfPath = Join-Path $UserBinDir $cli.Bin
        if (Test-Path $elfPath) {
            $manPath = Join-Path $RootDir ("apps\artan_cli\manifests\" + $cli.Bin + ".manifest")
            $cliIcon = if ($cli.Icon -ne "") { Join-Path $RootDir $cli.Icon } else { "" }
            if ($cliIcon -ne "" -and -not (Test-Path $cliIcon)) { $cliIcon = "" }
            $outBytes = $PackerType::Pack(
                $manPath,
                $elfPath,
                $cliIcon,
                (Join-Path $EspRoot $cli.Dest)
            )
            Write-Host "[Artan OS] Packed /$($cli.Dest.Replace('\','/')) ($outBytes B)" -ForegroundColor Green
        }
    }

    # Stage sample Setup Installer package (`/Artan/Users/calculator-setup.artapp`) for one-click Artan App Installer testing.
    $CalcPkg = Join-Path $EspRoot "Artan\Apps\calculator.artapp"
    if (Test-Path $CalcPkg) {
        $calcDir = Join-Path $RootDir "apps\artan_calculator"
        $setupBytes = $PackerType::PackInstaller(
            (Join-Path $calcDir "app.manifest"),
            $CalcPkg,
            (Join-Path $calcDir "assets\icon.png"),
            (Join-Path $EspRoot "Artan\Users\calculator-setup.artapp")
        )
        Write-Host "[Artan OS] Packed /Artan/Users/calculator-setup.artapp [INSTALLER] ($setupBytes B)" -ForegroundColor Magenta
    }

    # Stage branding images (`assets/Images`), wallpapers (`assets/Wallpapers`), and Artan SVG vector icon pack (`assets/Icons`).
    $AssetsImgDir = Join-Path $RootDir "assets\Images"
    if (Test-Path $AssetsImgDir) {
        Get-ChildItem -Path $AssetsImgDir -File | ForEach-Object {
            Copy-Item -Force $_.FullName (Join-Path $EspRoot "System\ui\Images\$($_.Name)")
        }
    }
    $AssetsWpDir = Join-Path $RootDir "assets\Wallpapers"
    if (Test-Path $AssetsWpDir) {
        Get-ChildItem -Path $AssetsWpDir -File | ForEach-Object {
            Copy-Item -Force $_.FullName (Join-Path $EspRoot "System\ui\Wallpapers\$($_.Name)")
        }
    }
    $AssetsIconDir = Join-Path $RootDir "assets\Icons"
    if (Test-Path $AssetsIconDir) {
        $iconFiles = Get-ChildItem -Path $AssetsIconDir -File
        foreach ($ic in $iconFiles) {
            Copy-Item -Force $ic.FullName (Join-Path $EspRoot "System\ui\Icons\$($ic.Name)")
        }
        Write-Host "[Artan OS] Staged $($iconFiles.Count) Artan Vector Pack icons into /System/ui/Icons" -ForegroundColor Cyan
    }
    # Stage TrueType fonts from `assets/Fonts` (open-source SIL OFL pack) and optional `assets/Fonts/local` (user custom .ttf).
    foreach ($fontDir in @((Join-Path $RootDir "assets\Fonts"), (Join-Path $RootDir "assets\Fonts\local"))) {
        if (Test-Path $fontDir) {
            Get-ChildItem -Path $fontDir -File -Filter "*.ttf" | ForEach-Object {
                Copy-Item -Force $_.FullName (Join-Path $EspRoot "System\Fonts\$($_.Name)")
            }
        }
    }

    # Stage default Artan OS configuration, language, and UI theme files.
    [System.IO.File]::WriteAllText(
        (Join-Path $EspRoot "Boot\boot.cfg"),
        "kernel=/Boot/kernel.elf`ngfx_mode=1280x720`nroot_layout=ArtanNative`npersistent_fat=true`n"
    )
    $UserReadme = Join-Path $EspRoot "Artan\Users\ReadMe.txt"
    [System.IO.File]::WriteAllText(
        $UserReadme,
        "Artan OS Persistent Storage Layout`n- User Homes  : /Artan/Users/<user>/{Desktop,Documents,Downloads,Pictures}`n- App Data    : /Data/Apps/<app.id>/*`n- App Logs    : /Data/Logs/<app.id>/log.txt`n- System Logs : /Data/Logs/System/crash*`n"
    )
    $AutostartCfg = Join-Path $EspRoot "Data\System\autostart.cfg"
    if (-not (Test-Path $AutostartCfg)) {
        [System.IO.File]::WriteAllText(
            $AutostartCfg,
            "# Artan OS Autostart Applications Configuration`n# Format: enabled|disabled ; <package_path> ; <optional_args> ; <label>`ndisabled;/System/Apps/terminal.artapp;;Artan Terminal`ndisabled;/System/Apps/monitor.artapp;;System Monitor`ndisabled;/System/Apps/filemanager.artapp;;File Manager`n"
        )
    }
    [System.IO.File]::WriteAllText(
        (Join-Path $EspRoot "System\ui\Themes\artan-ui.cfg"),
        "theme=Artan UI Dark`naccent=#1F6FEB`nsurface=#161B22`ncanvas=#0D1117`n"
    )
    if (-not (Test-Path (Join-Path $EspRoot "System\ui\Icons\artan-pack.cfg"))) {
        [System.IO.File]::WriteAllText(
            (Join-Path $EspRoot "System\ui\Icons\artan-pack.cfg"),
            "pack=Artan UI Adaptive`nmode=theme-aware`nsizes=16,20,24,32`n"
        )
    }
    [System.IO.File]::WriteAllText(
        (Join-Path $EspRoot "System\ui\Cursors\default.cur"),
        "cursor=arrow-12x18`nhotspot=0,0`n"
    )
    [System.IO.File]::WriteAllText(
        (Join-Path $EspRoot "System\Drivers\loaded.txt"),
        "uart_16550`npic_8259a`npit_8254`nrtc_mc146818`nps2_8042_kbd_trq_trf`nps2_intellimouse_wheel`npci_bus`nahci_sata_dma_rw`nnvme_probe`ne1000_tcpip_dhcp`nintel_hda_audio`nbluetooth_hci`nacpi_battery_power`ndisplay_gop_brightness`ngpu_pci`ncpu_cpuid_acpi_madt`nusb_xhci`n"
    )
    [System.IO.File]::WriteAllText(
        (Join-Path $EspRoot "System\Fonts\artan-sans.afnt"),
        "name=Artan Sans`nprofile=sans`ncell=8x16`nutf8_turkish=true`n"
    )
    [System.IO.File]::WriteAllText(
        (Join-Path $EspRoot "System\Fonts\artan-mono.afnt"),
        "name=Artan Mono`nprofile=mono`ncell=8x16`nutf8_turkish=true`n"
    )
    [System.IO.File]::WriteAllText(
        (Join-Path $EspRoot "System\Fonts\artan-bold.afnt"),
        "name=Artan Bold`nprofile=bold`ncell=8x16`nutf8_turkish=true`n"
    )
    # Stage system `.artloc` language catalogs (`assets/Languages/*.artloc` -> `/System/Languages/*.artloc`).
    $AssetsLangDir = Join-Path $RootDir "assets\Languages"
    if (Test-Path $AssetsLangDir) {
        $langFiles = Get-ChildItem -Path $AssetsLangDir -File -Filter "*.artloc"
        foreach ($lf in $langFiles) {
            Copy-Item -Force $lf.FullName (Join-Path $EspRoot "System\Languages\$($lf.Name)")
        }
        Write-Host "[Artan OS] Staged $($langFiles.Count) system .artloc language packs into /System/Languages" -ForegroundColor Cyan
    }

    $FatBuilderType::BuildFromDirectory($EspRoot, $DiskImgPath)
    Write-Host "[Artan OS] Built persistent 64 MiB SATA image at build\artan-disk.img (preserved $PreservedCount user/log files)" -ForegroundColor Green

    if ($Iso) {
        $LiveFlagPath = Join-Path $EspRoot "Boot\live.flag"
        [System.IO.File]::WriteAllText($LiveFlagPath, "ARTAN_LIVE_ISO=1`n")
        try {
            $stagedBytes = (Get-ChildItem -Path $EspRoot -Recurse -File | Measure-Object -Property Length -Sum).Sum
            # Use 30 MiB (61440 sectors <= u16::MAX) for universal El Torito UEFI compatibility when staged content fits;
            # automatically expand to 63 MiB (SectorCount=0 per UEFI Spec 13.3.2.1) if content grows beyond 27.5 MiB.
            $isoFatSectors = if ($stagedBytes -le (27.5 * 1MB)) { 61440 } else { 129024 }
            $efiPartBytes = $FatBuilderType::BuildRawFat16Partition($EspRoot, $isoFatSectors, "ARTAN_LIVE")
            $isoTotalBytes = $IsoBuilderType::BuildUefiIso($efiPartBytes, $IsoImgPath)
            $isoMiB = [Math]::Round($isoTotalBytes / 1MB, 2)
            Write-Host "[Artan OS] Built bootable UEFI Live ISO at build\artan-os.iso ($isoMiB MiB, VirtualBox/QEMU/VMware ready)" -ForegroundColor Cyan
        } finally {
            Remove-Item -Force $LiveFlagPath -ErrorAction SilentlyContinue
        }
    }
}

# 3. Optionally boot inside QEMU using OVMF UEFI firmware (`artan-disk.img` or `-Iso` CD-ROM).
if ($Run -or $BootOnly) {
    $bootTarget = if ($Iso) { $IsoImgPath } else { $DiskImgPath }
    if (-not (Test-Path $bootTarget)) {
        throw "Boot image not found at $bootTarget. Run .\scripts\build.ps1 first."
    }

    $QemuExe = Get-Command "qemu-system-x86_64" -ErrorAction SilentlyContinue
    if (-not $QemuExe) {
        throw "qemu-system-x86_64 not found in PATH or C:\Program Files\qemu."
    }

    $FirmwareCandidates = @(
        "C:\Program Files\qemu\share\edk2-x86_64-code.fd",
        "C:\Program Files\qemu\share\OVMF.fd"
    )
    $OvmfPath = $FirmwareCandidates | Where-Object { Test-Path $_ } | Select-Object -First 1
    if (-not $OvmfPath) {
        throw "UEFI firmware (edk2-x86_64-code.fd / OVMF.fd) not found in C:\Program Files\qemu\share."
    }

    $AccelArgs = if ($SoftwareTcg) {
        @("-accel", "tcg,thread=multi,tb-size=1024", "-cpu", "max")
    } else {
        @("-accel", "whpx,kernel-irqchip=off", "-cpu", "qemu64")
    }

    $MediaArgs = if ($Iso) {
        @("-cdrom", $IsoImgPath)
    } else {
        @("-drive", "format=raw,file=$DiskImgPath")
    }

    Write-Host "[Artan OS] Launching QEMU ($Cpus vCPUs, $Memory RAM, Accel=$($AccelArgs[1]), Media=$(Split-Path -Leaf $bootTarget))..." -ForegroundColor Cyan
    & $QemuExe.Source `
        @AccelArgs `
        -smp $Cpus `
        -m $Memory `
        -rtc base=utc `
        -machine q35 `
        -netdev user,id=net0 `
        -device e1000,netdev=net0 `
        -device ich9-intel-hda `
        -device qemu-xhci `
        -drive if=pflash,format=raw,readonly=on,file="$OvmfPath" `
        @MediaArgs `
        -serial stdio `
        -no-reboot
}
