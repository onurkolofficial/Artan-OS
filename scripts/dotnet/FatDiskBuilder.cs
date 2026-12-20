// ============================================================================
// Artan OS Raw MBR + FAT16 Disk Image Builder & State Preserver
// (`scripts/dotnet/FatDiskBuilder.cs`)
//
// Constructs a deterministic 64 MiB raw disk image (`build/artan-disk.img`)
// containing a standard MBR (`0xEF` EFI System Partition at LBA 2048) and a
// VFAT Long-File-Name-enabled FAT16 filesystem without requiring Windows
// Administrator privileges or external disk utilities.
//
// Also supports extracting persistent subtrees (`Artan/Users`, `Data/Artan`,
// `Data/System`, `System/Logs`) from an existing disk image before rebuilding
// so user data survives code rebuilds unless `-ResetDisk` is requested.
// ============================================================================

using System;
using System.Collections.Generic;
using System.IO;
using System.Text;

public static class FatDiskBuilder
{
    private const int SectorSize = 512;
    private const int TotalImageSectors = 131072; // 64 MiB
    private const int PartStartLba = 2048;        // 1 MiB alignment
    private const int PartSectors = TotalImageSectors - PartStartLba; // 129024 sectors (63 MiB)

    private const int SectorsPerCluster = 4;      // 2048 B per cluster -> 32,183 clusters (canonical FAT16)
    private const int ReservedSectors = 4;
    private const int NumFats = 2;
    private const int RootEntries = 512;          // 32 sectors
    private const int FatSizeSectors = 128;       // 32,768 16-bit entries
    private const int RootDirSectors = (RootEntries * 32) / SectorSize; // 32
    private const int FirstDataSector = ReservedSectors + (NumFats * FatSizeSectors) + RootDirSectors; // 292
    private const int ClusterBytes = SectorsPerCluster * SectorSize; // 2048

    private static readonly int[] LfnOffsets = new int[] { 1, 3, 5, 7, 9, 14, 16, 18, 20, 22, 24, 28, 30 };

    /// <summary>
    /// Extracts specified relative subtrees from an existing `artan-disk.img` into `destRoot`
    /// so user-written persistent files are preserved across kernel/OS rebuilds.
    /// </summary>
    public static int PreserveSubtrees(string diskPath, string destRoot, string[] relativeSubtrees)
    {
        if (!File.Exists(diskPath))
        {
            return 0;
        }

        byte[] img = File.ReadAllBytes(diskPath);
        if (img.Length < (PartStartLba + FirstDataSector + 16) * SectorSize)
        {
            return 0;
        }

        int partByteOff = PartStartLba * SectorSize;
        if (img[partByteOff + 510] != 0x55 || img[partByteOff + 511] != 0xAA)
        {
            return 0;
        }

        int spc = img[partByteOff + 13];
        int reserved = ReadU16(img, partByteOff + 14);
        int fats = img[partByteOff + 16];
        int rootEnts = ReadU16(img, partByteOff + 17);
        int fatSecs = ReadU16(img, partByteOff + 22);
        if (spc == 0 || fatSecs == 0 || rootEnts == 0)
        {
            return 0;
        }

        int rootSecs = ((rootEnts * 32) + 511) / 512;
        int firstData = reserved + fats * fatSecs + rootSecs;
        int preservedFiles = 0;

        foreach (string rel in relativeSubtrees)
        {
            string[] parts = rel.Split(new char[] { '/', '\\' }, StringSplitOptions.RemoveEmptyEntries);
            int? dirCluster = null; // null = root directory
            bool found = true;

            foreach (string comp in parts)
            {
                byte[] dirRaw = ReadDirBytes(img, partByteOff, reserved, fats, fatSecs, rootSecs, firstData, spc, dirCluster);
                List<ParsedEntry> entries = ParseDir(dirRaw);
                ParsedEntry match = entries.Find(e => e.IsDir && string.Equals(e.Name, comp, StringComparison.OrdinalIgnoreCase));
                if (match == null)
                {
                    found = false;
                    break;
                }
                dirCluster = match.FirstCluster;
            }

            if (found && dirCluster.HasValue)
            {
                string hostTarget = Path.Combine(destRoot, rel.Replace('/', Path.DirectorySeparatorChar));
                Directory.CreateDirectory(hostTarget);
                preservedFiles += ExtractDirRecursive(
                    img, partByteOff, reserved, fats, fatSecs, rootSecs, firstData, spc,
                    dirCluster.Value, hostTarget
                );
            }
        }

        return preservedFiles;
    }

    private static int ExtractDirRecursive(
        byte[] img, int partByteOff, int reserved, int fats, int fatSecs, int rootSecs, int firstData, int spc,
        int cluster, string hostDir)
    {
        int count = 0;
        byte[] raw = ReadDirBytes(img, partByteOff, reserved, fats, fatSecs, rootSecs, firstData, spc, cluster);
        List<ParsedEntry> entries = ParseDir(raw);

        foreach (ParsedEntry ent in entries)
        {
            if (string.Equals(ent.Name, ".keep", StringComparison.OrdinalIgnoreCase))
            {
                continue;
            }
            string outPath = Path.Combine(hostDir, ent.Name);
            if (ent.IsDir)
            {
                Directory.CreateDirectory(outPath);
                if (ent.FirstCluster >= 2)
                {
                    count += ExtractDirRecursive(
                        img, partByteOff, reserved, fats, fatSecs, rootSecs, firstData, spc,
                        ent.FirstCluster, outPath
                    );
                }
            }
            else
            {
                byte[] fileBytes = ReadChainBytes(img, partByteOff, reserved, spc, firstData, ent.FirstCluster, ent.Size);
                File.WriteAllBytes(outPath, fileBytes);
                count++;
            }
        }
        return count;
    }

    /// <summary>
    /// Builds a fresh 64 MiB MBR + FAT16 image at `diskPath` populated from `sourceRoot`.
    /// </summary>
    public static void BuildFromDirectory(string sourceRoot, string diskPath)
    {
        byte[] img = new byte[TotalImageSectors * SectorSize];

        // 1. Write standard MBR at LBA 0 with Partition 0 = 0xEF (EFI System Partition).
        int p0 = 0x1BE;
        img[p0 + 0] = 0x80; // Active/bootable
        img[p0 + 1] = 0x00;
        img[p0 + 2] = 0x02;
        img[p0 + 3] = 0x00;
        img[p0 + 4] = 0xEF; // EFI System Partition
        img[p0 + 5] = 0xFE;
        img[p0 + 6] = 0xFF;
        img[p0 + 7] = 0xFF;
        WriteU32(img, p0 + 8, (uint)PartStartLba);
        WriteU32(img, p0 + 12, (uint)PartSectors);
        img[510] = 0x55;
        img[511] = 0xAA;

        WriteFat16PartitionInto(img, PartStartLba, PartSectors, sourceRoot, "ARTAN_OS");

        string parentDir = Path.GetDirectoryName(diskPath);
        if (!string.IsNullOrEmpty(parentDir))
        {
            Directory.CreateDirectory(parentDir);
        }
        File.WriteAllBytes(diskPath, img);
    }

    /// <summary>
    /// Builds a raw (superfloppy, zero-MBR) FAT16 EFI System Partition image in memory
    /// for embedding as an El Torito UEFI boot image inside a bootable `.iso`.
    /// </summary>
    public static byte[] BuildRawFat16Partition(string sourceRoot, int partSectors, string volumeLabel)
    {
        if (partSectors < 8192 || (partSectors % 4) != 0)
        {
            throw new ArgumentOutOfRangeException("partSectors", "Must be >= 8192 and a multiple of 4 (2048-byte ISO sector alignment).");
        }
        byte[] img = new byte[partSectors * SectorSize];
        WriteFat16PartitionInto(img, 0, partSectors, sourceRoot, volumeLabel);
        return img;
    }

    private static void WriteFat16PartitionInto(
        byte[] img, int partStartLba, int partSectors, string sourceRoot, string volumeLabel)
    {
        // Write FAT16 Volume Boot Record (BPB) at `partStartLba`.
        int vbr = partStartLba * SectorSize;
        img[vbr + 0] = 0xEB;
        img[vbr + 1] = 0x3C;
        img[vbr + 2] = 0x90;
        WriteAsciiPadded(img, vbr + 3, "ARTANOS ", 8);
        WriteU16(img, vbr + 11, SectorSize);
        img[vbr + 13] = (byte)SectorsPerCluster;
        WriteU16(img, vbr + 14, (ushort)ReservedSectors);
        img[vbr + 16] = (byte)NumFats;
        WriteU16(img, vbr + 17, (ushort)RootEntries);
        if (partSectors < 65536)
        {
            WriteU16(img, vbr + 19, (ushort)partSectors);
            WriteU32(img, vbr + 32, 0);
        }
        else
        {
            WriteU16(img, vbr + 19, 0);
            WriteU32(img, vbr + 32, (uint)partSectors);
        }
        img[vbr + 21] = 0xF8;       // Fixed media descriptor
        WriteU16(img, vbr + 22, (ushort)FatSizeSectors);
        WriteU16(img, vbr + 24, 63);
        WriteU16(img, vbr + 26, 255);
        WriteU32(img, vbr + 28, (uint)partStartLba);
        img[vbr + 36] = 0x80;       // Drive number
        img[vbr + 37] = 0x00;
        img[vbr + 38] = 0x29;       // Extended boot signature
        WriteU32(img, vbr + 39, 0x20260601u);
        WriteAsciiPadded(img, vbr + 43, volumeLabel, 11);
        WriteAsciiPadded(img, vbr + 54, "FAT16   ", 8);
        img[vbr + 510] = 0x55;
        img[vbr + 511] = 0xAA;

        // Initialize reserved FAT entries 0 and 1.
        ushort[] fat = new ushort[FatSizeSectors * (SectorSize / 2)];
        fat[0] = 0xFFF8;
        fat[1] = 0xFFFF;
        int nextCluster = 2;

        // Populate root directory and recurse through all staged directories & files.
        byte[] rootBytes = BuildDirectoryStream(img, partStartLba, partSectors, fat, ref nextCluster, sourceRoot, 0, true);
        int rootOff = (partStartLba + ReservedSectors + NumFats * FatSizeSectors) * SectorSize;
        int maxRootBytes = RootDirSectors * SectorSize;
        if (rootBytes.Length > maxRootBytes)
        {
            throw new InvalidOperationException("Root directory entry table overflowed 512 slots.");
        }
        Buffer.BlockCopy(rootBytes, 0, img, rootOff, rootBytes.Length);

        // Serialize mirrored FAT #0 and FAT #1 tables into `img`.
        int fat0Off = (partStartLba + ReservedSectors) * SectorSize;
        int fat1Off = (partStartLba + ReservedSectors + FatSizeSectors) * SectorSize;
        for (int i = 0; i < fat.Length; i++)
        {
            WriteU16(img, fat0Off + i * 2, fat[i]);
            WriteU16(img, fat1Off + i * 2, fat[i]);
        }
    }

    private static byte[] BuildDirectoryStream(
        byte[] img, int partStartLba, int partSectors, ushort[] fat, ref int nextCluster, string hostDir, int selfCluster, bool isRoot)
    {
        List<byte> dirStream = new List<byte>();
        HashSet<string> usedShortNames = new HashSet<string>(StringComparer.Ordinal);

        if (!isRoot)
        {
            throw new InvalidOperationException("Use BuildSubdirCluster for non-root directories.");
        }

        PopulateDirectoryEntries(img, partStartLba, partSectors, fat, ref nextCluster, hostDir, 0, dirStream, usedShortNames);
        return dirStream.ToArray();
    }

    private static int BuildSubdirCluster(
        byte[] img, int partStartLba, int partSectors, ushort[] fat, ref int nextCluster, string hostDir, int parentCluster)
    {
        int myCluster = AllocCluster(partSectors, fat, ref nextCluster);
        List<byte> dirStream = new List<byte>();
        HashSet<string> usedShortNames = new HashSet<string>(StringComparer.Ordinal);

        // Standard `.` and `..` entries required on every FAT subdirectory.
        dirStream.AddRange(MakeRawShortEntry(".          ", 0x10, (ushort)myCluster, 0));
        dirStream.AddRange(MakeRawShortEntry("..         ", 0x10, (ushort)parentCluster, 0));

        PopulateDirectoryEntries(img, partStartLba, partSectors, fat, ref nextCluster, hostDir, myCluster, dirStream, usedShortNames);
        WriteBytesToChainStartingAt(img, partStartLba, partSectors, fat, ref nextCluster, myCluster, dirStream.ToArray());
        return myCluster;
    }

    private static void PopulateDirectoryEntries(
        byte[] img,
        int partStartLba,
        int partSectors,
        ushort[] fat,
        ref int nextCluster,
        string hostDir,
        int currentDirCluster,
        List<byte> dirStream,
        HashSet<string> usedShortNames)
    {
        string[] dirs = Directory.GetDirectories(hostDir);
        Array.Sort(dirs, StringComparer.OrdinalIgnoreCase);
        foreach (string subPath in dirs)
        {
            string name = Path.GetFileName(subPath);
            int childCluster = BuildSubdirCluster(img, partStartLba, partSectors, fat, ref nextCluster, subPath, currentDirCluster);
            AppendEntryWithOptionalLfn(dirStream, usedShortNames, name, 0x10, (ushort)childCluster, 0);
        }

        string[] files = Directory.GetFiles(hostDir);
        Array.Sort(files, StringComparer.OrdinalIgnoreCase);
        foreach (string filePath in files)
        {
            string name = Path.GetFileName(filePath);
            byte[] data = File.ReadAllBytes(filePath);
            ushort firstCluster = 0;
            if (data.Length > 0)
            {
                int startCl = AllocCluster(partSectors, fat, ref nextCluster);
                WriteBytesToChainStartingAt(img, partStartLba, partSectors, fat, ref nextCluster, startCl, data);
                firstCluster = (ushort)startCl;
            }
            AppendEntryWithOptionalLfn(dirStream, usedShortNames, name, 0x20, firstCluster, (uint)data.Length);
        }
    }

    private static int AllocCluster(int partSectors, ushort[] fat, ref int nextCluster)
    {
        int totalClusters = (partSectors - FirstDataSector) / SectorsPerCluster;
        if (nextCluster >= totalClusters + 2)
        {
            throw new InvalidOperationException("FAT16 image ran out of clusters during staging.");
        }
        int c = nextCluster++;
        fat[c] = 0xFFFF;
        return c;
    }

    private static void WriteBytesToChainStartingAt(
        byte[] img, int partStartLba, int partSectors, ushort[] fat, ref int nextCluster, int firstCluster, byte[] data)
    {
        int totalNeeded = Math.Max(1, (data.Length + ClusterBytes - 1) / ClusterBytes);
        int curr = firstCluster;

        for (int idx = 0; idx < totalNeeded; idx++)
        {
            if (idx > 0)
            {
                int next = AllocCluster(partSectors, fat, ref nextCluster);
                fat[curr] = (ushort)next;
                curr = next;
            }
            int diskByteOff = (partStartLba + FirstDataSector + (curr - 2) * SectorsPerCluster) * SectorSize;
            int srcOff = idx * ClusterBytes;
            int copyLen = Math.Min(ClusterBytes, Math.Max(0, data.Length - srcOff));
            if (copyLen > 0)
            {
                Buffer.BlockCopy(data, srcOff, img, diskByteOff, copyLen);
            }
        }
        fat[curr] = 0xFFFF;
    }

    private static void AppendEntryWithOptionalLfn(
        List<byte> dirStream,
        HashSet<string> usedShortNames,
        string name,
        byte attr,
        ushort firstCluster,
        uint size)
    {
        bool needLfn;
        byte[] short11 = GenerateShort11(name, usedShortNames, out needLfn);

        if (needLfn)
        {
            byte chk = LfnChecksum(short11);
            int numLfn = Math.Max(1, (name.Length + 12) / 13);
            for (int seq = numLfn; seq >= 1; seq--)
            {
                byte[] lfn = new byte[32];
                for (int i = 0; i < 32; i++) lfn[i] = 0xFF;
                lfn[0] = (byte)(seq | (seq == numLfn ? 0x40 : 0x00));
                lfn[11] = 0x0F;
                lfn[12] = 0x00;
                lfn[13] = chk;
                lfn[26] = 0x00;
                lfn[27] = 0x00;

                int baseIdx = (seq - 1) * 13;
                for (int k = 0; k < 13; k++)
                {
                    int idx = baseIdx + k;
                    ushort ch = idx < name.Length ? (ushort)name[idx] : (idx == name.Length ? (ushort)0x0000 : (ushort)0xFFFF);
                    WriteU16(lfn, LfnOffsets[k], ch);
                }
                dirStream.AddRange(lfn);
            }
        }

        ushort fatDate, fatTime;
        EncodeHostFatDateTime(DateTime.Now, out fatDate, out fatTime);

        byte[] ent = new byte[32];
        Buffer.BlockCopy(short11, 0, ent, 0, 11);
        ent[11] = attr;
        WriteU16(ent, 14, fatTime);
        WriteU16(ent, 16, fatDate);
        WriteU16(ent, 18, fatDate);
        WriteU16(ent, 22, fatTime);
        WriteU16(ent, 24, fatDate);
        WriteU16(ent, 26, firstCluster);
        WriteU32(ent, 28, (attr & 0x10) != 0 ? 0u : size);
        dirStream.AddRange(ent);
    }

    private static byte[] MakeRawShortEntry(string raw11Ascii, byte attr, ushort cluster, uint size)
    {
        ushort fatDate, fatTime;
        EncodeHostFatDateTime(DateTime.Now, out fatDate, out fatTime);

        byte[] ent = new byte[32];
        WriteAsciiPadded(ent, 0, raw11Ascii, 11);
        ent[11] = attr;
        WriteU16(ent, 14, fatTime);
        WriteU16(ent, 16, fatDate);
        WriteU16(ent, 18, fatDate);
        WriteU16(ent, 22, fatTime);
        WriteU16(ent, 24, fatDate);
        WriteU16(ent, 26, cluster);
        WriteU32(ent, 28, size);
        return ent;
    }

    private static void EncodeHostFatDateTime(DateTime dt, out ushort fatDate, out ushort fatTime)
    {
        int yr = Math.Max(1980, Math.Min(2107, dt.Year)) - 1980;
        fatDate = (ushort)((yr << 9) | (dt.Month << 5) | dt.Day);
        fatTime = (ushort)((dt.Hour << 11) | (dt.Minute << 5) | (dt.Second / 2));
    }

    private static byte[] GenerateShort11(string name, HashSet<string> used, out bool needLfn)
    {
        string trimmed = name.Trim(' ', '.');
        int dot = trimmed.LastIndexOf('.');
        string stem = dot > 0 ? trimmed.Substring(0, dot) : trimmed;
        string ext = dot > 0 ? trimmed.Substring(dot + 1) : "";
        bool extraDot = stem.IndexOf('.') >= 0;

        bool clean83 = !extraDot && stem.Length >= 1 && stem.Length <= 8 && ext.Length <= 3
            && IsCleanUpper83(stem) && IsCleanUpper83(ext) && trimmed == name;

        if (clean83)
        {
            string key = stem.PadRight(8, ' ') + ext.PadRight(3, ' ');
            if (!used.Contains(key))
            {
                used.Add(key);
                needLfn = false;
                return Encoding.ASCII.GetBytes(key);
            }
        }

        needLfn = true;
        StringBuilder sbStem = new StringBuilder();
        foreach (char c in stem)
        {
            if (sbStem.Length >= 6) break;
            if (char.IsLetterOrDigit(c) || c == '_' || c == '-') sbStem.Append(char.ToUpperInvariant(c));
        }
        if (sbStem.Length == 0) sbStem.Append("ARTAN");

        StringBuilder sbExt = new StringBuilder();
        foreach (char c in ext)
        {
            if (sbExt.Length >= 3) break;
            if (char.IsLetterOrDigit(c) || c == '_' || c == '-') sbExt.Append(char.ToUpperInvariant(c));
        }

        for (int n = 1; n <= 999; n++)
        {
            string sfx = "~" + n.ToString();
            int maxLen = Math.Max(1, 8 - sfx.Length);
            string pre = sbStem.ToString();
            if (pre.Length > maxLen) pre = pre.Substring(0, maxLen);
            string key = (pre + sfx).PadRight(8, ' ') + sbExt.ToString().PadRight(3, ' ');
            if (!used.Contains(key))
            {
                used.Add(key);
                return Encoding.ASCII.GetBytes(key);
            }
        }
        throw new InvalidOperationException("Too many short-name collisions in directory.");
    }

    private static bool IsCleanUpper83(string s)
    {
        foreach (char c in s)
        {
            bool ok = (c >= 'A' && c <= 'Z') || (c >= '0' && c <= '9') || c == '_' || c == '-';
            if (!ok) return false;
        }
        return true;
    }

    private static byte LfnChecksum(byte[] short11)
    {
        byte sum = 0;
        for (int i = 0; i < 11; i++)
        {
            sum = (byte)(((sum & 1) != 0 ? 0x80 : 0x00) + (sum >> 1) + short11[i]);
        }
        return sum;
    }

    private sealed class ParsedEntry
    {
        public string Name;
        public bool IsDir;
        public int FirstCluster;
        public int Size;
    }

    private static byte[] ReadDirBytes(
        byte[] img, int partByteOff, int reserved, int fats, int fatSecs, int rootSecs, int firstData, int spc, int? cluster)
    {
        if (!cluster.HasValue)
        {
            int rootOff = partByteOff + (reserved + fats * fatSecs) * SectorSize;
            byte[] buf = new byte[rootSecs * SectorSize];
            Buffer.BlockCopy(img, rootOff, buf, 0, buf.Length);
            return buf;
        }
        return ReadChainBytes(img, partByteOff, reserved, spc, firstData, cluster.Value, -1);
    }

    private static byte[] ReadChainBytes(
        byte[] img, int partByteOff, int reserved, int spc, int firstData, int startCluster, int exactSize)
    {
        if (startCluster < 2 || exactSize == 0) return new byte[0];
        List<byte> outBytes = new List<byte>();
        int clBytes = spc * SectorSize;
        int fatOff = partByteOff + reserved * SectorSize;
        int curr = startCluster;
        int guard = 0;

        while (curr >= 2 && curr < 0xFFF8 && guard < 65536)
        {
            guard++;
            int dataOff = partByteOff + (firstData + (curr - 2) * spc) * SectorSize;
            int take = exactSize < 0 ? clBytes : Math.Min(clBytes, exactSize - outBytes.Count);
            byte[] tmp = new byte[take];
            Buffer.BlockCopy(img, dataOff, tmp, 0, take);
            outBytes.AddRange(tmp);
            if (exactSize >= 0 && outBytes.Count >= exactSize) break;
            curr = ReadU16(img, fatOff + curr * 2);
        }
        return outBytes.ToArray();
    }

    private static List<ParsedEntry> ParseDir(byte[] raw)
    {
        List<ParsedEntry> list = new List<ParsedEntry>();
        string[] lfnParts = new string[20];
        int lfnMax = 0;

        for (int off = 0; off + 32 <= raw.Length; off += 32)
        {
            byte b0 = raw[off];
            if (b0 == 0x00) break;
            if (b0 == 0xE5) { lfnMax = 0; continue; }

            byte attr = raw[off + 11];
            if (attr == 0x0F)
            {
                int seq = b0 & 0x1F;
                if ((b0 & 0x40) != 0)
                {
                    Array.Clear(lfnParts, 0, lfnParts.Length);
                    lfnMax = Math.Min(seq, 20);
                }
                if (seq >= 1 && seq <= 20)
                {
                    StringBuilder sb = new StringBuilder();
                    foreach (int p in LfnOffsets)
                    {
                        ushort ch = ReadU16(raw, off + p);
                        if (ch == 0x0000 || ch == 0xFFFF) break;
                        sb.Append((char)ch);
                    }
                    lfnParts[seq - 1] = sb.ToString();
                    if (seq > lfnMax) lfnMax = seq;
                }
                continue;
            }
            if ((attr & 0x08) != 0) { lfnMax = 0; continue; }

            string name;
            if (lfnMax > 0)
            {
                StringBuilder full = new StringBuilder();
                for (int i = 0; i < lfnMax; i++) if (lfnParts[i] != null) full.Append(lfnParts[i]);
                lfnMax = 0;
                name = full.ToString();
            }
            else
            {
                string s = Encoding.ASCII.GetString(raw, off, 8).TrimEnd(' ');
                string e = Encoding.ASCII.GetString(raw, off + 8, 3).TrimEnd(' ');
                name = e.Length > 0 ? (s + "." + e) : s;
            }

            if (name == "." || name == ".." || name.Length == 0) continue;

            list.Add(new ParsedEntry
            {
                Name = name,
                IsDir = (attr & 0x10) != 0,
                FirstCluster = ReadU16(raw, off + 26),
                Size = (int)ReadU32(raw, off + 28),
            });
        }
        return list;
    }

    private static ushort ReadU16(byte[] b, int off)
    {
        return (ushort)(b[off] | (b[off + 1] << 8));
    }

    private static uint ReadU32(byte[] b, int off)
    {
        return (uint)(b[off] | (b[off + 1] << 8) | (b[off + 2] << 16) | (b[off + 3] << 24));
    }

    private static void WriteU16(byte[] b, int off, ushort val)
    {
        b[off] = (byte)(val & 0xFF);
        b[off + 1] = (byte)((val >> 8) & 0xFF);
    }

    private static void WriteU32(byte[] b, int off, uint val)
    {
        b[off] = (byte)(val & 0xFF);
        b[off + 1] = (byte)((val >> 8) & 0xFF);
        b[off + 2] = (byte)((val >> 16) & 0xFF);
        b[off + 3] = (byte)((val >> 24) & 0xFF);
    }

    private static void WriteAsciiPadded(byte[] b, int off, string s, int len)
    {
        for (int i = 0; i < len; i++)
        {
            b[off + i] = i < s.Length ? (byte)s[i] : (byte)' ';
        }
    }
}
