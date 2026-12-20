// ============================================================================
// Artan OS Zero-Dependency UEFI El Torito ISO9660 Image Builder
// (`scripts/dotnet/IsoImageBuilder.cs`)
//
// Constructs a standard ECMA-119 (ISO 9660) + El Torito UEFI (`Platform 0xEF`,
// No-Emulation) bootable optical disc image (`build/artan-os.iso`) directly
// from a raw FAT16 EFI System Partition image — requiring zero external tools
// (`xorriso`, `mkisofs`, `oscdimg`) and zero Administrator privileges.
//
// Tested for VirtualBox (Enable EFI), QEMU OVMF (`-cdrom`), and VMware UEFI.
// ============================================================================

using System;
using System.IO;
using System.Text;

public static class IsoImageBuilder
{
    private const int IsoSector = 2048;

    private const uint LbaPvd = 16;
    private const uint LbaBootRecord = 17;
    private const uint LbaTerminator = 18;
    private const uint LbaBootCatalog = 19;
    private const uint LbaPathTableL = 20;
    private const uint LbaPathTableM = 21;
    private const uint LbaRootDir = 22;
    private const uint LbaReadme = 23;
    private const uint LbaEfiImage = 24;
    private const uint TrailingPadSectors = 150; // Standard 300 KiB optical read-ahead pad

    /// <summary>
    /// Writes a bootable UEFI El Torito ISO9660 image at `isoPath` embedding `efiPartitionImage`.
    /// </summary>
    public static long BuildUefiIso(byte[] efiPartitionImage, string isoPath)
    {
        if (efiPartitionImage == null || efiPartitionImage.Length < 4096)
        {
            throw new ArgumentException("EFI partition image is empty or invalid.", "efiPartitionImage");
        }
        if ((efiPartitionImage.Length % IsoSector) != 0)
        {
            throw new ArgumentException("EFI partition image byte length must be a multiple of 2048.", "efiPartitionImage");
        }

        byte[] readmeBytes = Encoding.ASCII.GetBytes(
            "Artan OS 1.0 - 64-bit Bare-Metal UEFI Live ISO\r\n" +
            "==============================================\r\n\r\n" +
            "VirtualBox Quick Setup:\r\n" +
            "  1. Type: Other | Version: Other/Unknown (64-bit)\r\n" +
            "  2. Memory: 2048 MB or 4096 MB | CPUs: 2-4\r\n" +
            "  3. System -> Motherboard -> Enable EFI (required!)\r\n" +
            "  4. System -> Motherboard -> Pointing Device: PS/2 Mouse\r\n" +
            "  5. Display -> Video Memory: 64-128 MB | Graphics: VMSVGA or VBoxSVGA\r\n" +
            "  6. Storage -> Attach artan-os.iso to Optical Drive (IDE or SATA)\r\n" +
            "  7. Start VM! Artan OS boots directly into a writable Live RAM-Disk session.\r\n"
        );
        if (readmeBytes.Length > IsoSector)
        {
            throw new InvalidOperationException("README.TXT exceeded one 2048-byte ISO sector.");
        }

        uint efiIsoSectors = (uint)(efiPartitionImage.Length / IsoSector);
        uint totalIsoSectors = LbaEfiImage + efiIsoSectors + TrailingPadSectors;

        byte[] iso = new byte[(long)totalIsoSectors * IsoSector];
        DateTime now = DateTime.UtcNow;

        // --------------------------------------------------------------------
        // 1. Sector 16: ISO 9660 Primary Volume Descriptor (PVD)
        // --------------------------------------------------------------------
        int pvd = (int)(LbaPvd * IsoSector);
        iso[pvd + 0] = 0x01; // Primary Volume Descriptor
        WriteAscii(iso, pvd + 1, "CD001");
        iso[pvd + 6] = 0x01; // Version
        WriteAsciiPadded(iso, pvd + 8, "ARTAN OS X86_64", 32);
        WriteAsciiPadded(iso, pvd + 40, "ARTAN_OS_LIVE", 32);
        WriteBothU32(iso, pvd + 80, totalIsoSectors);
        WriteBothU16(iso, pvd + 120, 1);         // Volume Set Size
        WriteBothU16(iso, pvd + 124, 1);         // Volume Sequence Number
        WriteBothU16(iso, pvd + 128, IsoSector); // Logical Block Size = 2048
        WriteBothU32(iso, pvd + 132, 10);        // Path Table Size (root entry = 10 bytes)
        WriteLeU32(iso, pvd + 140, LbaPathTableL);
        WriteBeU32(iso, pvd + 148, LbaPathTableM);

        // Root Directory Record (34 bytes) at offset 156 inside PVD
        byte[] rootDot = BuildDirRecord(LbaRootDir, IsoSector, 0x02, new byte[] { 0x00 }, now);
        Buffer.BlockCopy(rootDot, 0, iso, pvd + 156, rootDot.Length);

        WriteAsciiPadded(iso, pvd + 190, "ARTAN_OS", 128);                    // Volume Set ID
        WriteAsciiPadded(iso, pvd + 318, "ARTAN OS PROJECT", 128);            // Publisher ID
        WriteAsciiPadded(iso, pvd + 446, "ARTAN OS ISO BUILDER", 128);        // Data Preparer ID
        WriteAsciiPadded(iso, pvd + 574, "ARTAN OS 1.0 UEFI LIVE ISO", 128);  // Application ID
        WriteAsciiPadded(iso, pvd + 702, "", 37);
        WriteAsciiPadded(iso, pvd + 739, "", 37);
        WriteAsciiPadded(iso, pvd + 776, "", 37);
        WritePvdTimestamp(iso, pvd + 813, now);
        WritePvdTimestamp(iso, pvd + 830, now);
        WritePvdEmptyTimestamp(iso, pvd + 847);
        WritePvdTimestamp(iso, pvd + 864, now);
        iso[pvd + 881] = 0x01; // File Structure Version

        // --------------------------------------------------------------------
        // 2. Sector 17: El Torito Boot Record Volume Descriptor
        // --------------------------------------------------------------------
        int br = (int)(LbaBootRecord * IsoSector);
        iso[br + 0] = 0x00; // Boot Record
        WriteAscii(iso, br + 1, "CD001");
        iso[br + 6] = 0x01;
        WriteAscii(iso, br + 7, "EL TORITO SPECIFICATION");
        WriteLeU32(iso, br + 71, LbaBootCatalog);

        // --------------------------------------------------------------------
        // 3. Sector 18: Volume Descriptor Set Terminator
        // --------------------------------------------------------------------
        int term = (int)(LbaTerminator * IsoSector);
        iso[term + 0] = 0xFF;
        WriteAscii(iso, term + 1, "CD001");
        iso[term + 6] = 0x01;

        // --------------------------------------------------------------------
        // 4. Sector 19: El Torito Boot Catalog (UEFI Platform 0xEF, No Emulation)
        // --------------------------------------------------------------------
        int cat = (int)(LbaBootCatalog * IsoSector);

        // 4a. Validation Entry (bytes 0..31)
        iso[cat + 0] = 0x01; // Header ID
        iso[cat + 1] = 0xEF; // Platform ID = UEFI
        WriteAscii(iso, cat + 4, "Artan OS UEFI");
        iso[cat + 30] = 0x55;
        iso[cat + 31] = 0xAA;

        ushort sum = 0;
        for (int i = 0; i < 32; i += 2)
        {
            if (i == 28) continue;
            sum = (ushort)(sum + (iso[cat + i] | (iso[cat + i + 1] << 8)));
        }
        ushort checksum = (ushort)(0x10000 - sum);
        WriteLeU16(iso, cat + 28, checksum);

        // 4b. Initial / Default Boot Entry (bytes 32..63)
        int def = cat + 32;
        uint sectors512 = (uint)(efiPartitionImage.Length / 512);
        // Per UEFI Spec 13.3.2.1: use exact 512-byte sector count when <= 65535; else 0 (full image).
        ushort catalogSectorCount = sectors512 <= 0xFFFF ? (ushort)sectors512 : (ushort)0;
        iso[def + 0] = 0x88; // Bootable
        iso[def + 1] = 0x00; // No Emulation
        WriteLeU16(iso, def + 2, 0x0000);
        iso[def + 4] = 0x00; // System Type
        iso[def + 5] = 0x00;
        WriteLeU16(iso, def + 6, catalogSectorCount);
        WriteLeU32(iso, def + 8, LbaEfiImage);

        // --------------------------------------------------------------------
        // 5. Sectors 20 & 21: Type-L and Type-M Path Tables (Root entry only)
        // --------------------------------------------------------------------
        int ptl = (int)(LbaPathTableL * IsoSector);
        iso[ptl + 0] = 1; // Directory Identifier Length
        iso[ptl + 1] = 0; // Extended Attribute Record Length
        WriteLeU32(iso, ptl + 2, LbaRootDir);
        WriteLeU16(iso, ptl + 6, 1);
        iso[ptl + 8] = 0x00;

        int ptm = (int)(LbaPathTableM * IsoSector);
        iso[ptm + 0] = 1;
        iso[ptm + 1] = 0;
        WriteBeU32(iso, ptm + 2, LbaRootDir);
        WriteBeU16(iso, ptm + 6, 1);
        iso[ptm + 8] = 0x00;

        // --------------------------------------------------------------------
        // 6. Sector 22: Root Directory Records (`.`, `..`, `EFIBOOT.IMG;1`, `README.TXT;1`)
        // --------------------------------------------------------------------
        int dirOff = (int)(LbaRootDir * IsoSector);
        byte[] dotRec = BuildDirRecord(LbaRootDir, IsoSector, 0x02, new byte[] { 0x00 }, now);
        byte[] dotDotRec = BuildDirRecord(LbaRootDir, IsoSector, 0x02, new byte[] { 0x01 }, now);
        byte[] efiRec = BuildDirRecord(
            LbaEfiImage, (uint)efiPartitionImage.Length, 0x00, Encoding.ASCII.GetBytes("EFIBOOT.IMG;1"), now);
        byte[] readmeRec = BuildDirRecord(
            LbaReadme, (uint)readmeBytes.Length, 0x00, Encoding.ASCII.GetBytes("README.TXT;1"), now);

        Buffer.BlockCopy(dotRec, 0, iso, dirOff, dotRec.Length);
        dirOff += dotRec.Length;
        Buffer.BlockCopy(dotDotRec, 0, iso, dirOff, dotDotRec.Length);
        dirOff += dotDotRec.Length;
        Buffer.BlockCopy(efiRec, 0, iso, dirOff, efiRec.Length);
        dirOff += efiRec.Length;
        Buffer.BlockCopy(readmeRec, 0, iso, dirOff, readmeRec.Length);

        // --------------------------------------------------------------------
        // 7. Sector 23: README.TXT & Sectors 24+: Embedded FAT16 EFI Partition
        // --------------------------------------------------------------------
        Buffer.BlockCopy(readmeBytes, 0, iso, (int)(LbaReadme * IsoSector), readmeBytes.Length);
        Buffer.BlockCopy(efiPartitionImage, 0, iso, (int)(LbaEfiImage * IsoSector), efiPartitionImage.Length);

        string parent = Path.GetDirectoryName(isoPath);
        if (!string.IsNullOrEmpty(parent))
        {
            Directory.CreateDirectory(parent);
        }
        File.WriteAllBytes(isoPath, iso);
        return iso.LongLength;
    }

    private static byte[] BuildDirRecord(uint lba, uint dataLen, byte flags, byte[] ident, DateTime dt)
    {
        int rawLen = 33 + ident.Length;
        int recLen = (rawLen % 2 == 0) ? rawLen : rawLen + 1;
        byte[] rec = new byte[recLen];
        rec[0] = (byte)recLen;
        rec[1] = 0; // Extended attribute length
        WriteBothU32(rec, 2, lba);
        WriteBothU32(rec, 10, dataLen);
        rec[18] = (byte)Math.Max(0, dt.Year - 1900);
        rec[19] = (byte)dt.Month;
        rec[20] = (byte)dt.Day;
        rec[21] = (byte)dt.Hour;
        rec[22] = (byte)dt.Minute;
        rec[23] = (byte)dt.Second;
        rec[24] = 0; // UTC offset
        rec[25] = flags;
        rec[26] = 0;
        rec[27] = 0;
        WriteBothU16(rec, 28, 1); // Volume sequence number
        rec[32] = (byte)ident.Length;
        Buffer.BlockCopy(ident, 0, rec, 33, ident.Length);
        return rec;
    }

    private static void WritePvdTimestamp(byte[] buf, int off, DateTime dt)
    {
        string s = string.Format(
            "{0:D4}{1:D2}{2:D2}{3:D2}{4:D2}{5:D2}00",
            dt.Year, dt.Month, dt.Day, dt.Hour, dt.Minute, dt.Second);
        WriteAscii(buf, off, s);
        buf[off + 16] = 0;
    }

    private static void WritePvdEmptyTimestamp(byte[] buf, int off)
    {
        WriteAscii(buf, off, "0000000000000000");
        buf[off + 16] = 0;
    }

    private static void WriteAscii(byte[] buf, int off, string text)
    {
        byte[] b = Encoding.ASCII.GetBytes(text);
        Buffer.BlockCopy(b, 0, buf, off, b.Length);
    }

    private static void WriteAsciiPadded(byte[] buf, int off, string text, int len)
    {
        for (int i = 0; i < len; i++)
        {
            buf[off + i] = (byte)' ';
        }
        byte[] b = Encoding.ASCII.GetBytes(text);
        int n = Math.Min(len, b.Length);
        Buffer.BlockCopy(b, 0, buf, off, n);
    }

    private static void WriteLeU16(byte[] buf, int off, ushort v)
    {
        buf[off + 0] = (byte)(v & 0xFF);
        buf[off + 1] = (byte)((v >> 8) & 0xFF);
    }

    private static void WriteBeU16(byte[] buf, int off, ushort v)
    {
        buf[off + 0] = (byte)((v >> 8) & 0xFF);
        buf[off + 1] = (byte)(v & 0xFF);
    }

    private static void WriteBothU16(byte[] buf, int off, ushort v)
    {
        WriteLeU16(buf, off, v);
        WriteBeU16(buf, off + 2, v);
    }

    private static void WriteLeU32(byte[] buf, int off, uint v)
    {
        buf[off + 0] = (byte)(v & 0xFF);
        buf[off + 1] = (byte)((v >> 8) & 0xFF);
        buf[off + 2] = (byte)((v >> 16) & 0xFF);
        buf[off + 3] = (byte)((v >> 24) & 0xFF);
    }

    private static void WriteBeU32(byte[] buf, int off, uint v)
    {
        buf[off + 0] = (byte)((v >> 24) & 0xFF);
        buf[off + 1] = (byte)((v >> 16) & 0xFF);
        buf[off + 2] = (byte)((v >> 8) & 0xFF);
        buf[off + 3] = (byte)(v & 0xFF);
    }

    private static void WriteBothU32(byte[] buf, int off, uint v)
    {
        WriteLeU32(buf, off, v);
        WriteBeU32(buf, off + 4, v);
    }
}
