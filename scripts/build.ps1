<#
.SYNOPSIS
    Builds the Artan OS bootloader, kernel, and Ring 3 user-space apps/drivers,
    stages the native Artan OS filesystem hierarchy + assets into a persistent
    256 MiB 3-partition Hybrid UEFI ESP + Native AFS + Hidden Recovery disk image
    (`build\artan-disk.img`), and optionally launches QEMU.

.DESCRIPTION
    1. Compiles `artan-boot` (x86_64-unknown-uefi).
    2. Compiles `artan-kernel` (x86_64-unknown-none, higher-half) using `kernel/.cargo/config.toml`.
    3. Compiles all standalone Ring 3 `.artapp` apps and `.artdrv` modular drivers using `sdk/`.
    4. Stages `/Boot`, `/Artan`, `/Data`, and `/System` (including branding, wallpapers, fonts,
       languages, and security roots), preserving existing persistent user files and recovery
       snapshots from `build\artan-disk.img` unless `-ResetDisk` is given.
    5. Builds `build\artan-disk.img` (256 MiB Hybrid UEFI ESP + Native AFS + Hidden Recovery,
       zero-Python via `scripts/dotnet/AfsDiskBuilder.cs`) and optionally boots QEMU.
#>
param(
    [switch]$Release,
    [switch]$Run,
    [switch]$ResetDisk,
    [switch]$BootOnly,
    [switch]$Iso,
    [switch]$Uninstalled,
    [switch]$SoftwareTcg,
    [string]$Memory = "4G",
    [int]$Cpus = 6,
    [string]$Display = ""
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
        @{ Dir = "apps\artan_calculator";  Bin = "calculator";  Dest = "System\Apps\calculator.artapp" },
        @{ Dir = "apps\artan_guide";       Bin = "uikit";       Dest = "System\Apps\uikit.artapp"      },
        @{ Dir = "apps\artan_monitor";     Bin = "monitor";     Dest = "System\Apps\monitor.artapp"    },
        @{ Dir = "apps\artan_devices";     Bin = "devices";     Dest = "System\Apps\devices.artapp"    },
        @{ Dir = "apps\artan_filemanager"; Bin = "filemanager"; Dest = "System\Apps\filemanager.artapp"},
        @{ Dir = "apps\artan_settings";    Bin = "settings";    Dest = "System\Apps\settings.artapp"   },
        @{ Dir = "apps\artan_terminal";    Bin = "terminal";    Dest = "System\Apps\terminal.artapp"   },
        @{ Dir = "apps\artan_installer";   Bin = "installer";   Dest = "System\Apps\installer.artapp"  },
        @{ Dir = "apps\artan_store";       Bin = "store";       Dest = "System\Apps\store.artapp"      },
        @{ Dir = "apps\artan_capture";     Bin = "capture";     Dest = "System\Apps\capture.artapp"    },
        @{ Dir = "apps\artan_notepad";     Bin = "notepad";     Dest = "System\Apps\notepad.artapp"    },
        @{ Dir = "apps\artan_photos";      Bin = "photos";      Dest = "System\Apps\photos.artapp"     },
        @{ Dir = "apps\artan_clock";       Bin = "clock";       Dest = "System\Apps\clock.artapp"      },
        @{ Dir = "apps\artan_video";       Bin = "video";       Dest = "System\Apps\video.artapp"      },
        @{ Dir = "apps\artan_camera";      Bin = "camera";      Dest = "System\Apps\camera.artapp"     },
        @{ Dir = "apps\artan_media";       Bin = "media";       Dest = "System\Apps\media.artapp"      },
        @{ Dir = "apps\artan_archive";     Bin = "archive";     Dest = "System\Apps\archive.artapp"    },
        @{ Dir = "apps\artan_desktop";     Bin = "desktop";     Dest = "System\Apps\desktop.artapp"    },
        @{ Dir = "apps\artan_shell";       Bin = "shell";       Dest = "System\Apps\shell.artapp"      },
        @{ Dir = "apps\artan_crashtest";   Bin = "crashtest";   Dest = "Artan\Apps\crashtest.artapp"   }
    )
    foreach ($app in $StandaloneApps) {
        $appDir = Join-Path $RootDir $app.Dir
        if (Test-Path (Join-Path $appDir "Cargo.toml")) {
            Invoke-CargoBuild -Label ("artan-" + $app.Bin) -WorkDir $appDir -TargetTriple "x86_64-unknown-none" -TargetOutDir $UserTargetDir
        }
    }

    $StandaloneDrivers = @(
        @{ Dir = "drivers\artan_drv_telemetry";  Bin = "sys_telemetry";     Dest = "System\Drivers\sys_telemetry.artdrv";    Fw = "assets\telemetry.fw"; System = $true  },
        @{ Dir = "drivers\artan_drv_bluetooth";  Bin = "bluetooth";         Dest = "System\Drivers\bluetooth.artdrv";        Fw = "";                    System = $true  },
        @{ Dir = "drivers\artan_drv_battery";    Bin = "battery";           Dest = "System\Drivers\battery.artdrv";          Fw = "";                    System = $true  },
        @{ Dir = "drivers\artan_drv_gpu";        Bin = "gpu";               Dest = "System\Drivers\gpu.artdrv";              Fw = "";                    System = $true  },
        @{ Dir = "drivers\artan_drv_display";     Bin = "display_modeset";   Dest = "System\Drivers\display_modeset.artdrv";  Fw = "";                    System = $true  },
        @{ Dir = "drivers\artan_drv_audio";       Bin = "audio_hda";         Dest = "System\Drivers\audio_hda.artdrv";        Fw = "";                    System = $true  },
        @{ Dir = "drivers\artan_drv_net_e1000";   Bin = "net_e1000";         Dest = "System\Drivers\net_e1000.artdrv";        Fw = "";                    System = $true  },
        @{ Dir = "drivers\artan_drv_net_virtio";  Bin = "net_virtio";        Dest = "System\Drivers\net_virtio.artdrv";       Fw = "";                    System = $true  },
        @{ Dir = "drivers\artan_drv_net_rtl81xx"; Bin = "net_rtl81xx";       Dest = "System\Drivers\net_rtl81xx.artdrv";      Fw = "";                    System = $true  },
        @{ Dir = "drivers\artan_drv_usb_xhci";    Bin = "usb_xhci";          Dest = "System\Drivers\usb_xhci.artdrv";         Fw = "";                    System = $true  },
        @{ Dir = "drivers\artan_drv_camera";      Bin = "camera_uvc";        Dest = "System\Drivers\camera_uvc.artdrv";       Fw = "";                    System = $true  },
        @{ Dir = "drivers\artan_drv_vgpu_probe";  Bin = "sample_vendor_gpu"; Dest = "Artan\Drivers\sample_vendor_gpu.artdrv"; Fw = "";                    System = $false }
    )
    foreach ($drv in $StandaloneDrivers) {
        $drvDir = Join-Path $RootDir $drv.Dir
        if (Test-Path (Join-Path $drvDir "Cargo.toml")) {
            Invoke-CargoBuild -Label ("drv-" + $drv.Bin) -WorkDir $drvDir -TargetTriple "x86_64-unknown-none" -TargetOutDir $UserTargetDir
        }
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
        "Artan\Users\artan\Music",
        "Artan\Users\artan\Pictures",
        "Artan\Users\artan\Scripts",
        "Artan\Users\artan\Videos",
        "Artan\Users\guest\Desktop",
        "Artan\Users\guest\Documents",
        "Artan\Users\guest\Downloads",
        "Artan\Users\guest\Music",
        "Artan\Users\guest\Pictures",
        "Artan\Users\guest\Scripts",
        "Artan\Users\guest\Videos",
        "Artan\Apps",
        "Artan\Drivers",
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
        "System\Scripts",
        "System\Security",
        "System\Logs"
    )

    foreach ($rel in $ArtanDirs) {
        New-Item -ItemType Directory -Force -Path (Join-Path $EspRoot $rel) | Out-Null
    }

    # Compile C# disk image, ISO9660 El Torito & .artapp packager helpers (content-hashed names avoid stale types in long-lived PowerShell sessions).
    $DotNetDir = Join-Path $PSScriptRoot "dotnet"
    $csPath = Join-Path $DotNetDir "FatDiskBuilder.cs"
    $fbHash = (Get-FileHash -Path $csPath -Algorithm SHA256).Hash.Substring(0, 8)
    $FatBuilderTypeName = "FatDiskBuilder_$fbHash"
    if (-not ($FatBuilderTypeName -as [type])) {
        $fbSrc = [System.IO.File]::ReadAllText($csPath) -replace "public static class FatDiskBuilder\b", "public static class $FatBuilderTypeName"
        Add-Type -TypeDefinition $fbSrc
    }
    $FatBuilderType = $FatBuilderTypeName -as [type]

    $afsCsPath = Join-Path $DotNetDir "AfsDiskBuilder.cs"
    $afsHash = (Get-FileHash -Path $afsCsPath -Algorithm SHA256).Hash.Substring(0, 8)
    $AfsBuilderTypeName = "AfsDiskBuilder_$afsHash"
    if (-not ($AfsBuilderTypeName -as [type])) {
        $afsSrc = [System.IO.File]::ReadAllText($afsCsPath, [System.Text.Encoding]::UTF8) -replace "public static class AfsDiskBuilder\b", "public static class $AfsBuilderTypeName"
        Add-Type -TypeDefinition $afsSrc
    }
    $AfsBuilderType = $AfsBuilderTypeName -as [type]

    $isoCsPath = Join-Path $DotNetDir "IsoImageBuilder.cs"
    $isoHash = (Get-FileHash -Path $isoCsPath -Algorithm SHA256).Hash.Substring(0, 8)
    $IsoBuilderTypeName = "IsoImageBuilder_$isoHash"
    if (-not ($IsoBuilderTypeName -as [type])) {
        $isoSrc = [System.IO.File]::ReadAllText($isoCsPath) -replace "public static class IsoImageBuilder\b", "public static class $IsoBuilderTypeName"
        Add-Type -TypeDefinition $isoSrc
    }
    $IsoBuilderType = $IsoBuilderTypeName -as [type]

    $apPath = Join-Path $DotNetDir "ArtAppPacker.cs"
    $apHash = (Get-FileHash -Path $apPath -Algorithm SHA256).Hash.Substring(0, 8)
    $PackerTypeName = "ArtAppPacker_$apHash"
    if (-not ($PackerTypeName -as [type])) {
        $apSrc = [System.IO.File]::ReadAllText($apPath) -replace "public static class ArtAppPacker\b", "public static class $PackerTypeName"
        Add-Type -ReferencedAssemblies System.Numerics -TypeDefinition $apSrc
    }
    $PackerType = $PackerTypeName -as [type]

    $dpPath = Join-Path $DotNetDir "ArtDrvPacker.cs"
    $dpHash = (Get-FileHash -Path $dpPath -Algorithm SHA256).Hash.Substring(0, 8)
    $DrvPackerTypeName = "ArtDrvPacker_$dpHash"
    if (-not ($DrvPackerTypeName -as [type])) {
        $dpSrc = [System.IO.File]::ReadAllText($dpPath) -replace "public static class ArtDrvPacker\b", "public static class $DrvPackerTypeName"
        Add-Type -ReferencedAssemblies System.Numerics -TypeDefinition $dpSrc
    }
    $DrvPackerType = $DrvPackerTypeName -as [type]

    # Stage UEFI hardware bootstrap binary and `/Boot/kernel.elf` into a clean factory `build\esp`.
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

    # Pack Ring 3 modular `.artdrv` System & 3rd-Party drivers (CRC32 + Ed25519 signed).
    foreach ($drv in $StandaloneDrivers) {
        $elfPath = Join-Path $UserBinDir $drv.Bin
        if (Test-Path $elfPath) {
            $drvDir = Join-Path $RootDir $drv.Dir
            $fwPath = if ($drv.Fw -ne "") { Join-Path $drvDir $drv.Fw } else { "" }
            if ($fwPath -ne "" -and -not (Test-Path $fwPath)) { $fwPath = "" }
            $cfgPath = Join-Path $drvDir "config.cfg"
            if (-not (Test-Path $cfgPath)) { $cfgPath = "" }
            $outBytes = $DrvPackerType::Pack(
                (Join-Path $drvDir "driver.manifest"),
                $elfPath,
                $fwPath,
                $cfgPath,
                [bool]$drv.System,
                (Join-Path $EspRoot $drv.Dest)
            )
            $tierTag = if ($drv.System) { "System" } else { "3rd-Party" }
            $fwTag = if ($fwPath -ne "") { " [+fw:$(Split-Path -Leaf $fwPath)]" } else { "" }
            Write-Host "[Artan OS] Packed /$($drv.Dest.Replace('\','/')) ($outBytes B) [$tierTag]$fwTag" -ForegroundColor Green
        }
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
    $AssetsScriptsDir = Join-Path $RootDir "assets\Scripts"
    if (Test-Path $AssetsScriptsDir) {
        $scFiles = Get-ChildItem -Path $AssetsScriptsDir -Filter "*.artsc" -File
        foreach ($sc in $scFiles) {
            Copy-Item -Force $sc.FullName (Join-Path $EspRoot "System\Scripts\$($sc.Name)")
        }
        Write-Host "[Artan OS] Staged $($scFiles.Count) system .artsc script(s) into /System/Scripts" -ForegroundColor Cyan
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
            Get-ChildItem -Path $fontDir -File | Where-Object { $_.Extension -ieq ".ttf" -or $_.Name -ieq "OFL.txt" } | ForEach-Object {
                Copy-Item -Force $_.FullName (Join-Path $EspRoot "System\Fonts\$($_.Name)")
            }
        }
    }

    # Stage default Artan OS configuration, language, and UI theme files (factory defaults).
    $DefaultBootCfg = "kernel=/Boot/kernel.elf`ngfx_mode=1280x720`nroot_layout=ArtanNative`nroot_fs=afs`npersistent_afs=true`n"
    $DefaultUserReadme = "Artan OS Persistent Storage Layout`n- User Homes  : /Artan/Users/<user>/{Desktop,Documents,Downloads,Pictures}`n- App Data    : /Data/Apps/<app.id>/*`n- App Logs    : /Data/Logs/<app.id>/log.txt`n- System Logs : /Data/Logs/System/crash*`n"
    $DefaultAutostartCfg = "# Artan OS Autostart Applications Configuration`n# Format: enabled|disabled ; <package_path> ; <optional_args> ; <label>`ndisabled;/System/Apps/terminal.artapp;;Artan Terminal`ndisabled;/System/Apps/monitor.artapp;;System Monitor`ndisabled;/System/Apps/filemanager.artapp;;File Manager`n"

    [System.IO.File]::WriteAllText((Join-Path $EspRoot "Boot\boot.cfg"), $DefaultBootCfg)
    [System.IO.File]::WriteAllText((Join-Path $EspRoot "Artan\Users\ReadMe.txt"), $DefaultUserReadme)
    [System.IO.File]::WriteAllText((Join-Path $EspRoot "Data\System\autostart.cfg"), $DefaultAutostartCfg)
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
    # Stage system `.artloc` language catalogs (`assets/Languages/*.artloc` -> `/System/Languages/*.artloc`).
    $AssetsLangDir = Join-Path $RootDir "assets\Languages"
    if (Test-Path $AssetsLangDir) {
        $langFiles = Get-ChildItem -Path $AssetsLangDir -File -Filter "*.artloc"
        foreach ($lf in $langFiles) {
            Copy-Item -Force $lf.FullName (Join-Path $EspRoot "System\Languages\$($lf.Name)")
        }
        Write-Host "[Artan OS] Staged $($langFiles.Count) system .artloc language packs into /System/Languages" -ForegroundColor Cyan
    }
    # Stage embedded Root CA trust store (`assets/Security/*` -> `/System/Security/*`).
    $AssetsSecDir = Join-Path $RootDir "assets\Security"
    if (Test-Path $AssetsSecDir) {
        $secFiles = Get-ChildItem -Path $AssetsSecDir -File
        foreach ($sf in $secFiles) {
            Copy-Item -Force $sf.FullName (Join-Path $EspRoot "System\Security\$($sf.Name)")
        }
        Write-Host "[Artan OS] Staged $($secFiles.Count) security trust file(s) into /System/Security" -ForegroundColor Cyan
    }

    # Build UEFI Live ISO BEFORE preserving local disk state so the ISO is always 100% factory-clean
    # (zero test logs, zero modified settings, zero local user artifacts).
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
            Write-Host "[Artan OS] Built clean factory UEFI Live ISO at build\artan-os.iso ($isoMiB MiB, zero runtime test data/logs)" -ForegroundColor Cyan
        } finally {
            Remove-Item -Force $LiveFlagPath -ErrorAction SilentlyContinue
        }
    }

    # Stage factory-clean Hidden Recovery Partition (`ARTAN_RECOVERY`, 64 MiB AFS) BEFORE merging local state.
    $RecoveryRoot = Join-Path $RootDir "build\esp_recovery"
    $InstalledCfgPath = Join-Path $EspRoot "Data\System\installed.cfg"
    if (-not $Uninstalled) {
        [System.IO.File]::WriteAllText($InstalledCfgPath, "installed=true`nversion=1.0.0.2701`n", (New-Object System.Text.UTF8Encoding($false)))
    } else {
        Remove-Item -Force $InstalledCfgPath -ErrorAction SilentlyContinue
    }
    $factoryStats = $AfsBuilderType::StageFactoryRecoveryDir($EspRoot, $RecoveryRoot, "1.0.0.2701")
    $FactoryFiles = $factoryStats[0]
    $FactoryBytes = $factoryStats[1]
    $PreservedSnaps = 0
    if ((Test-Path $DiskImgPath) -and (-not $ResetDisk)) {
        $PreservedSnaps = $AfsBuilderType::PreserveRecoverySnapshots($DiskImgPath, $RecoveryRoot)
    }

    # Preserve persistent user/data files from existing `artan-disk.img` (pure .NET AFS reader + legacy FAT16 auto-migration).
    $PreserveSubtrees = @("Artan/Users", "Data/Apps", "Data/Artan", "Data/Logs", "Data/System", "System/Logs")
    $PreservedCount = 0
    if ((Test-Path $DiskImgPath) -and (-not $ResetDisk)) {
        if ($AfsBuilderType::HasAfsPartition($DiskImgPath)) {
            $PreservedCount = $AfsBuilderType::PreserveSubtrees($DiskImgPath, $EspRoot, $PreserveSubtrees)
            if ($PreservedCount -lt 0) { $PreservedCount = 0 }
        } else {
            $PreservedCount = $FatBuilderType::PreserveSubtrees($DiskImgPath, $EspRoot, $PreserveSubtrees)
        }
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
    # Remove retired test installer & legacy user-app calculator copies if carried over from an older disk.
    foreach ($retired in @("Artan\Users\calculator-setup.artapp", "Artan\Apps\calculator.artapp", "Artan\Apps\note.artapp")) {
        $rp = Join-Path $EspRoot $retired
        if (Test-Path $rp) { Remove-Item -Force $rp -ErrorAction SilentlyContinue }
    }
    Get-ChildItem -Path (Join-Path $EspRoot "Artan\Users") -Directory | ForEach-Object {
        foreach ($sub in @("Desktop", "Documents", "Downloads", "Music", "Pictures", "Videos")) {
            New-Item -ItemType Directory -Force -Path (Join-Path $_.FullName $sub) | Out-Null
        }
        # Migrate legacy `Notes.artcut` (pointing to removed `note.artapp`) -> `Notepad.artcut` (`/System/Apps/notepad.artapp`).
        $legacyNotesCut = Join-Path $_.FullName "Desktop\Notes.artcut"
        if (Test-Path $legacyNotesCut) {
            Remove-Item -Force $legacyNotesCut -ErrorAction SilentlyContinue
            $newNotepadCut = Join-Path $_.FullName "Desktop\Notepad.artcut"
            if (-not (Test-Path $newNotepadCut)) {
                [System.IO.File]::WriteAllText(
                    $newNotepadCut,
                    "[ArtCut]`nversion=1`nname=Notepad`nname_key=shortcut.notepad`nkind=app`ntarget=/System/Apps/notepad.artapp`nicon=notes`ncol=1`nrow=0`n"
                )
            }
        }
        # Rewrite any Desktop shortcut targeting old `/Artan/Apps/calculator.artapp` -> `/System/Apps/calculator.artapp`.
        Get-ChildItem -Path (Join-Path $_.FullName "Desktop") -File -Filter "*.artcut" -ErrorAction SilentlyContinue | ForEach-Object {
            $cText = [System.IO.File]::ReadAllText($_.FullName)
            if ($cText -match "/Artan/Apps/calculator\.artapp") {
                [System.IO.File]::WriteAllText($_.FullName, ($cText -replace "/Artan/Apps/calculator\.artapp", "/System/Apps/calculator.artapp"))
            }
        }
    }
    $AutostartCfg = Join-Path $EspRoot "Data\System\autostart.cfg"
    if (Test-Path $AutostartCfg) {
        $asText = [System.IO.File]::ReadAllText($AutostartCfg)
        if ($asText -match "/Artan/Apps/calculator\.artapp") {
            [System.IO.File]::WriteAllText($AutostartCfg, ($asText -replace "/Artan/Apps/calculator\.artapp", "/System/Apps/calculator.artapp"))
        }
    } else {
        [System.IO.File]::WriteAllText($AutostartCfg, $DefaultAutostartCfg)
    }
    [System.IO.File]::WriteAllText((Join-Path $EspRoot "Artan\Users\ReadMe.txt"), $DefaultUserReadme)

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

    if (-not $Uninstalled) {
        [System.IO.File]::WriteAllText($InstalledCfgPath, "installed=true`nversion=1.0.0.2701`n", (New-Object System.Text.UTF8Encoding($false)))
    } else {
        Remove-Item -Force $InstalledCfgPath -ErrorAction SilentlyContinue
    }

    # Stage minimal UEFI EFI System Partition (Part 1: 60 MiB FAT16) + Full AFS Root (Part 2: ARTAN_OS) + Hidden AFS Recovery (Part 3: ARTAN_RECOVERY).
    $EfiRoot = Join-Path $RootDir "build\esp_efi"
    if (Test-Path $EfiRoot) { Remove-Item -Recurse -Force $EfiRoot }
    New-Item -ItemType Directory -Force -Path (Join-Path $EfiRoot "EFI\BOOT") | Out-Null
    New-Item -ItemType Directory -Force -Path (Join-Path $EfiRoot "Boot") | Out-Null
    Copy-Item -Force (Join-Path $EspRoot "EFI\BOOT\BOOTX64.EFI") (Join-Path $EfiRoot "EFI\BOOT\BOOTX64.EFI")
    Copy-Item -Force (Join-Path $EspRoot "Boot\kernel.elf") (Join-Path $EfiRoot "Boot\kernel.elf")
    Copy-Item -Force (Join-Path $EspRoot "Boot\boot.cfg") (Join-Path $EfiRoot "Boot\boot.cfg")
    if (-not $Uninstalled) {
        [System.IO.File]::WriteAllText((Join-Path $EfiRoot "Boot\installed.flag"), "ARTAN_INSTALLED=1`n", (New-Object System.Text.UTF8Encoding($false)))
    }

    $EfiPartBytes = $FatBuilderType::BuildRawFat16Partition($EfiRoot, $AfsBuilderType::EfiSectors, "ARTAN_EFI")
    $AfsBuilderType::BuildHybridDisk($EfiPartBytes, $EspRoot, $DiskImgPath, $RecoveryRoot)
    $factoryKiB = [Math]::Floor($FactoryBytes / 1024)
    Write-Host "[Artan OS] Built persistent 256 MiB Hybrid UEFI+AFS+Recovery SATA image at build\artan-disk.img (preserved $PreservedCount user/log, $PreservedSnaps recovery snapshot, $FactoryFiles factory files / $factoryKiB KiB)" -ForegroundColor Green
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

    $EffectiveDisplay = if ($Display -ne "") {
        $Display
    } else {
        $dispHelp = & $QemuExe.Source -display help 2>$null
        if ($dispHelp -and ($dispHelp | Where-Object { $_.Trim() -eq "sdl" })) {
            "sdl"
        } else {
            ""
        }
    }

    $DisplayArgs = if ($EffectiveDisplay -ne "") {
        @("-display", $EffectiveDisplay)
    } else {
        @()
    }

    $UsbPointerDev = if ($EffectiveDisplay -like "sdl*") { "usb-mouse" } else { "usb-tablet" }
    $DisplayLabel = if ($EffectiveDisplay -ne "") { $EffectiveDisplay } else { "default" }
    Write-Host "[Artan OS] Launching QEMU ($Cpus vCPUs, $Memory RAM, Accel=$($AccelArgs[1]), Display=$DisplayLabel, Pointer=$UsbPointerDev, Media=$(Split-Path -Leaf $bootTarget))..." -ForegroundColor Cyan
    & $QemuExe.Source `
        @AccelArgs `
        @DisplayArgs `
        -smp $Cpus `
        -m $Memory `
        -rtc base=utc `
        -machine q35 `
        -netdev user,id=net0,ipv6=on `
        -device e1000,netdev=net0 `
        -device ich9-intel-hda `
        -device hda-duplex `
        -device qemu-xhci `
        -device $UsbPointerDev `
        -device usb-kbd `
        -drive if=pflash,format=raw,readonly=on,file="$OvmfPath" `
        @MediaArgs `
        -serial stdio `
        -no-reboot
}
