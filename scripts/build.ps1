<#
.SYNOPSIS
    Builds the Artan OS bootloader, kernel, and Ring 3 user-space apps, stages
    the native Artan OS filesystem hierarchy + assets into a persistent 64 MiB
    MBR+FAT16 disk image (`build\artan-disk.img`), and optionally launches QEMU.

.DESCRIPTION
    1. Compiles `artan-boot` (x86_64-unknown-uefi).
    2. Compiles `artan-kernel` (x86_64-unknown-none, higher-half) using `kernel/.cargo/config.toml`.
    3. Compiles `artan-user` Ring 3 ELF64 binaries using `user/.cargo/config.toml`.
    4. Stages `/Boot`, `/Artan`, `/Data`, and `/System` (including branding & wallpapers from `assets/`),
       preserving existing persistent user files from `build\artan-disk.img` unless `-ResetDisk` is given.
    5. Builds `build\artan-disk.img` (64 MiB MBR + VFAT FAT16) and boots QEMU when `-Run` or `-BootOnly` is passed.
#>
param(
    [switch]$Release,
    [switch]$Run,
    [switch]$ResetDisk,
    [switch]$BootOnly,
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

    # 1. Build custom UEFI bootloader, 64-bit higher-half kernel, and Ring 3 user apps.
    Invoke-CargoBuild -Label "artan-boot"   -WorkDir $RootDir                       -TargetTriple "x86_64-unknown-uefi" -TargetOutDir $MainTargetDir -Package "artan-boot"
    Invoke-CargoBuild -Label "artan-kernel" -WorkDir (Join-Path $RootDir "kernel") -TargetTriple "x86_64-unknown-none" -TargetOutDir $MainTargetDir
    if (Test-Path (Join-Path $RootDir "user\Cargo.toml")) {
        Invoke-CargoBuild -Label "artan-user" -WorkDir (Join-Path $RootDir "user") -TargetTriple "x86_64-unknown-none" -TargetOutDir $UserTargetDir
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
        "Artan\Apps",
        "Data\Artan",
        "Data\System",
        "Data\Temp",
        "System\ui\Themes",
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

    # Compile C# disk image helper once per PowerShell session.
    if (-not ("FatDiskBuilder" -as [type])) {
        $csPath = Join-Path $PSScriptRoot "FatDiskBuilder.cs"
        Add-Type -TypeDefinition ([System.IO.File]::ReadAllText($csPath))
    }

    # Preserve persistent user/data files from existing `artan-disk.img` unless `-ResetDisk` is requested.
    $PreservedCount = 0
    if ((Test-Path $DiskImgPath) -and (-not $ResetDisk)) {
        $PreservedCount = [FatDiskBuilder]::PreserveSubtrees(
            $DiskImgPath,
            $EspRoot,
            @("Artan/Users", "Data/Artan", "Data/System", "System/Logs")
        )
    }

    # Stage UEFI hardware bootstrap binary and `/Boot/kernel.elf`.
    $BootEfiSrc   = Join-Path $MainTargetDir "x86_64-unknown-uefi\$ProfileDir\artan-boot.efi"
    $KernelElfSrc = Join-Path $MainTargetDir "x86_64-unknown-none\$ProfileDir\artan-kernel"

    Copy-Item -Force $BootEfiSrc   (Join-Path $EspRoot "EFI\BOOT\BOOTX64.EFI")
    Copy-Item -Force $KernelElfSrc (Join-Path $EspRoot "Boot\kernel.elf")

    # Stage Ring 3 user-space ELF64 applications into `/Artan/Apps` and `/System/Apps`.
    $UserBinDir = Join-Path $UserTargetDir "x86_64-unknown-none\$ProfileDir"
    foreach ($uApp in @("hello", "note")) {
        if (Test-Path (Join-Path $UserBinDir $uApp)) {
            Copy-Item -Force (Join-Path $UserBinDir $uApp) (Join-Path $EspRoot "Artan\Apps\$uApp.elf")
        }
    }
    foreach ($sApp in @("sysinfo", "listdir")) {
        if (Test-Path (Join-Path $UserBinDir $sApp)) {
            Copy-Item -Force (Join-Path $UserBinDir $sApp) (Join-Path $EspRoot "System\Apps\$sApp.elf")
        }
    }

    # Stage branding images (`assets/Images`) and wallpapers (`assets/Wallpapers`).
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

    # Stage default Artan OS configuration, language, and UI theme files.
    [System.IO.File]::WriteAllText(
        (Join-Path $EspRoot "Boot\boot.cfg"),
        "kernel=/Boot/kernel.elf`ngfx_mode=1280x720`nroot_layout=ArtanNative`npersistent_fat=true`n"
    )
    $UserReadme = Join-Path $EspRoot "Artan\Users\ReadMe.txt"
    if (-not (Test-Path $UserReadme)) {
        [System.IO.File]::WriteAllText(
            $UserReadme,
            "Artan OS Persistent User Home (/Artan/Users)`nFiles written here or under /Data/Artan survive reboots on artan-disk.img.`n"
        )
    }
    [System.IO.File]::WriteAllText(
        (Join-Path $EspRoot "System\ui\Themes\artan-ui.cfg"),
        "theme=Artan UI Dark`naccent=#1F6FEB`nsurface=#161B22`ncanvas=#0D1117`n"
    )
    [System.IO.File]::WriteAllText(
        (Join-Path $EspRoot "System\ui\Cursors\default.cur"),
        "cursor=arrow-12x18`nhotspot=0,0`n"
    )
    [System.IO.File]::WriteAllText(
        (Join-Path $EspRoot "System\Drivers\loaded.txt"),
        "uart_16550`npic_8259a`npit_8254`nrtc_mc146818`nps2_8042`npci_bus`nahci_sata_dma_rw`n"
    )
    [System.IO.File]::WriteAllText(
        (Join-Path $EspRoot "System\Fonts\vga8x8.fnt"),
        "font=Artan Builtin 8x16 UI`nrange=0x20..0x7E`n"
    )
    [System.IO.File]::WriteAllText(
        (Join-Path $EspRoot "System\Languages\tr-TR.txt"),
        "code=tr-TR`nname=Turkce`nwelcome=Artan OS'a Hos Geldiniz!`n"
    )
    [System.IO.File]::WriteAllText(
        (Join-Path $EspRoot "System\Languages\en-US.txt"),
        "code=en-US`nname=English`nwelcome=Welcome to Artan OS!`n"
    )

    [FatDiskBuilder]::BuildFromDirectory($EspRoot, $DiskImgPath)
    Write-Host "[Artan OS] Built persistent 64 MiB SATA image at build\artan-disk.img (preserved $PreservedCount user/log files)" -ForegroundColor Green
}

# 3. Optionally boot inside QEMU using OVMF UEFI firmware and persistent `artan-disk.img`.
if ($Run -or $BootOnly) {
    if (-not (Test-Path $DiskImgPath)) {
        throw "Disk image not found at $DiskImgPath. Run .\scripts\build.ps1 first."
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

    Write-Host "[Artan OS] Launching QEMU ($Cpus vCPUs, $Memory RAM, Accel=$($AccelArgs[1]))..." -ForegroundColor Cyan
    & $QemuExe.Source `
        @AccelArgs `
        -smp $Cpus `
        -m $Memory `
        -rtc base=utc `
        -machine q35 `
        -drive if=pflash,format=raw,readonly=on,file="$OvmfPath" `
        -drive format=raw,file="$DiskImgPath" `
        -serial stdio `
        -no-reboot
}
