// ============================================================================
// Artan OS Hybrid UEFI ESP + Native AFS (`ARTANFS1`) Disk Image Builder
// (`scripts/dotnet/AfsDiskBuilder.cs`)
//
// Zero-dependency .NET C# 5 equivalent of `scripts/lib/afs_disk.py`.
// Builds the 256 MiB 3-partition Hybrid MBR disk image (`build/artan-disk.img`):
//   - Partition 1 (0xEF,  60 MiB, LBA   2048..124927): FAT16 UEFI ESP (`ARTAN_EFI`)
//   - Partition 2 (0x83, 131 MiB, LBA 124928..393215): Native Journaled AFS (`ARTAN_OS`)
//   - Partition 3 (0x27,  64 MiB, LBA 393216..524287): Hidden AFS Recovery (`ARTAN_RECOVERY`)
//
// Also reads existing AFS partitions (with backup superblock fallback and WAL
// replay) to preserve persistent user/data subtrees and `/snapshots` across rebuilds.
// ============================================================================

using System;
using System.Collections.Generic;
using System.IO;
using System.Text;

public static class AfsDiskBuilder
{
    public const int SectorSize = 512;
    public const int TotalImageSectors = 524288; // 256 MiB

    // Partition 1: 60 MiB FAT16 UEFI EFI System Partition (1 MiB aligned)
    public const int EfiStartLba = 2048;
    public const int EfiSectors = 122880;

    // Partition 2: 131 MiB Native AFS Root Partition (4 KiB aligned)
    public const int AfsStartLba = EfiStartLba + EfiSectors; // 124928
    public const int AfsSectors = 268288;

    // Partition 3: 64 MiB Hidden Native AFS Recovery Partition (MBR type 0x27, 4 KiB aligned)
    public const int RecoveryStartLba = AfsStartLba + AfsSectors; // 393216
    public const int RecoverySectors = TotalImageSectors - RecoveryStartLba; // 131072
    public const byte RecoveryPartType = 0x27;
    public const string RecoveryLabel = "ARTAN_RECOVERY";

    public const int AfsBlockSize = 4096;
    public const uint AfsVersion = 1;
    public const int AfsInodeSize = 256;
    public const int AfsInodesPerBlock = AfsBlockSize / AfsInodeSize; // 16
    public const int AfsDefaultJournalBlocks = 16;
    public const int AfsInlineCap = 128;
    public const uint AfsFlagClean = 1u << 0;

    private const uint JournalStateEmpty = 0;
    private const uint JournalStateCommitted = 2;

    private const ushort InodeKindFree = 0;
    private const ushort InodeKindFile = 1;
    private const ushort InodeKindDir = 2;

    private const uint InodeFlagInline = 1u << 0;

    private static readonly byte[] AfsMagic = Encoding.ASCII.GetBytes("ARTANFS1");
    private static readonly byte[] AfsJournalMagic = Encoding.ASCII.GetBytes("AFSJRNL1");
    private static readonly DateTime UnixEpoch = new DateTime(1970, 1, 1, 0, 0, 0, DateTimeKind.Utc);
    private static readonly UTF8Encoding Utf8NoBom = new UTF8Encoding(false);

    private static readonly uint[] Crc32Table = BuildCrc32Table();

    private static uint[] BuildCrc32Table()
    {
        uint[] tbl = new uint[256];
        for (uint i = 0; i < 256; i++)
        {
            uint c = i;
            for (int b = 0; b < 8; b++)
            {
                c = (c & 1u) != 0 ? (0xEDB88320u ^ (c >> 1)) : (c >> 1);
            }
            tbl[i] = c;
        }
        return tbl;
    }

    public static uint Crc32(byte[] data, int offset, int count)
    {
        uint crc = 0xFFFFFFFFu;
        int end = offset + count;
        for (int i = offset; i < end; i++)
        {
            crc = Crc32Table[(crc ^ data[i]) & 0xFFu] ^ (crc >> 8);
        }
        return ~crc;
    }

    private static long ToUnixSeconds(DateTime utc)
    {
        return (long)(utc.ToUniversalTime() - UnixEpoch).TotalSeconds;
    }

    private static void WriteU16(byte[] b, int off, ushort v)
    {
        b[off] = (byte)(v & 0xFF);
        b[off + 1] = (byte)((v >> 8) & 0xFF);
    }

    private static void WriteU32(byte[] b, int off, uint v)
    {
        b[off] = (byte)(v & 0xFF);
        b[off + 1] = (byte)((v >> 8) & 0xFF);
        b[off + 2] = (byte)((v >> 16) & 0xFF);
        b[off + 3] = (byte)((v >> 24) & 0xFF);
    }

    private static void WriteU64(byte[] b, int off, ulong v)
    {
        WriteU32(b, off, (uint)(v & 0xFFFFFFFFUL));
        WriteU32(b, off + 4, (uint)(v >> 32));
    }

    private static void WriteI64(byte[] b, int off, long v)
    {
        WriteU64(b, off, (ulong)v);
    }

    private static ushort ReadU16(byte[] b, int off)
    {
        return (ushort)(b[off] | (b[off + 1] << 8));
    }

    private static uint ReadU32(byte[] b, int off)
    {
        return (uint)(b[off] | (b[off + 1] << 8) | (b[off + 2] << 16) | (b[off + 3] << 24));
    }

    private static ulong ReadU64(byte[] b, int off)
    {
        return (ulong)ReadU32(b, off) | ((ulong)ReadU32(b, off + 4) << 32);
    }

    private static bool BytesMatch(byte[] buf, int off, byte[] expected)
    {
        if (off < 0 || off + expected.Length > buf.Length) return false;
        for (int i = 0; i < expected.Length; i++)
        {
            if (buf[off + i] != expected[i]) return false;
        }
        return true;
    }

    private static void WriteMbrPartitionEntry(byte[] mbr, int slot, byte bootable, byte partType, uint startLba, uint sectorCount)
    {
        int off = 0x1BE + slot * 16;
        mbr[off + 0] = bootable;
        mbr[off + 1] = 0xFE;
        mbr[off + 2] = 0xFF;
        mbr[off + 3] = 0xFF;
        mbr[off + 4] = partType;
        mbr[off + 5] = 0xFE;
        mbr[off + 6] = 0xFF;
        mbr[off + 7] = 0xFF;
        WriteU32(mbr, off + 8, startLba);
        WriteU32(mbr, off + 12, sectorCount);
    }

    private static byte[] EncodeSuperblock(
        ulong totalBlocks,
        ulong journalStart,
        uint journalBlocks,
        uint bitmapBlocks,
        ulong bitmapStart,
        ulong inodeTableStart,
        uint inodeCount,
        uint rootInode,
        ulong dataStart,
        ulong freeBlocks,
        uint freeInodes,
        uint flags,
        ulong journalSeq,
        byte[] volUuid,
        long createdUtc,
        string label,
        long mountedUtc)
    {
        byte[] blk = new byte[AfsBlockSize];
        Buffer.BlockCopy(AfsMagic, 0, blk, 0, 8);
        WriteU32(blk, 8, AfsVersion);
        WriteU32(blk, 12, (uint)AfsBlockSize);
        WriteU64(blk, 16, totalBlocks);
        WriteU64(blk, 24, journalStart);
        WriteU32(blk, 32, journalBlocks);
        WriteU32(blk, 36, bitmapBlocks);
        WriteU64(blk, 40, bitmapStart);
        WriteU64(blk, 48, inodeTableStart);
        WriteU32(blk, 56, inodeCount);
        WriteU32(blk, 60, rootInode);
        WriteU64(blk, 64, dataStart);
        WriteU64(blk, 72, freeBlocks);
        WriteU32(blk, 80, freeInodes);
        WriteU32(blk, 84, flags);
        WriteU64(blk, 88, journalSeq);
        Buffer.BlockCopy(volUuid, 0, blk, 96, Math.Min(16, volUuid.Length));
        WriteI64(blk, 112, createdUtc);
        byte[] lbl = Utf8NoBom.GetBytes(label ?? "");
        int lblLen = Math.Min(31, lbl.Length);
        Buffer.BlockCopy(lbl, 0, blk, 120, lblLen);
        WriteI64(blk, 152, mountedUtc);
        uint crc = Crc32(blk, 0, 160);
        WriteU32(blk, 160, crc);
        return blk;
    }

    private static byte[] EncodeInode(
        uint inodeNo,
        ushort kind,
        ushort mode,
        uint uid,
        uint gid,
        uint linksCount,
        uint flags,
        ulong size,
        long ctimeUtc,
        long mtimeUtc,
        long atimeUtc,
        ulong indirectExtentBlock,
        byte[] payload)
    {
        byte[] raw = new byte[AfsInodeSize];
        WriteU32(raw, 0, inodeNo);
        WriteU16(raw, 4, kind);
        WriteU16(raw, 6, mode);
        WriteU32(raw, 8, uid);
        WriteU32(raw, 12, gid);
        WriteU32(raw, 16, linksCount);
        WriteU32(raw, 20, flags);
        WriteU64(raw, 24, size);
        WriteI64(raw, 32, ctimeUtc);
        WriteI64(raw, 40, mtimeUtc);
        WriteI64(raw, 48, atimeUtc);
        WriteU64(raw, 56, indirectExtentBlock);
        if (payload != null && payload.Length > 0)
        {
            Buffer.BlockCopy(payload, 0, raw, 64, Math.Min(128, payload.Length));
        }
        uint crc = Crc32(raw, 0, 252);
        WriteU32(raw, 252, crc);
        return raw;
    }

    private static byte[] PackSingleDirectExtent(uint logicalBlk, uint blkCnt, ulong physBlk)
    {
        byte[] buf = new byte[128];
        WriteU32(buf, 0, logicalBlk);
        WriteU32(buf, 4, blkCnt);
        WriteU64(buf, 8, physBlk);
        return buf;
    }

    private sealed class DirEntrySpec
    {
        public uint InodeNo;
        public byte Kind;
        public string Name;
    }

    private static byte[] PackDirectoryBlocks(List<DirEntrySpec> entries)
    {
        List<byte[]> blocks = new List<byte[]>();
        byte[] cur = new byte[AfsBlockSize];
        int pos = 0;
        int lastEntryPos = -1;

        for (int i = 0; i < entries.Count; i++)
        {
            DirEntrySpec e = entries[i];
            byte[] nb = Utf8NoBom.GetBytes(e.Name);
            if (nb.Length == 0 || nb.Length > 255) continue;
            int recLen = (8 + nb.Length + 7) & ~7;
            if (pos + recLen > AfsBlockSize)
            {
                if (lastEntryPos >= 0)
                {
                    WriteU16(cur, lastEntryPos + 4, (ushort)(AfsBlockSize - lastEntryPos));
                }
                else
                {
                    WriteU32(cur, 0, 0);
                    WriteU16(cur, 4, (ushort)AfsBlockSize);
                }
                blocks.Add(cur);
                cur = new byte[AfsBlockSize];
                pos = 0;
                lastEntryPos = -1;
            }

            WriteU32(cur, pos + 0, e.InodeNo);
            WriteU16(cur, pos + 4, (ushort)recLen);
            cur[pos + 6] = (byte)nb.Length;
            cur[pos + 7] = e.Kind;
            Buffer.BlockCopy(nb, 0, cur, pos + 8, nb.Length);
            lastEntryPos = pos;
            pos += recLen;
        }

        if (lastEntryPos >= 0)
        {
            WriteU16(cur, lastEntryPos + 4, (ushort)(AfsBlockSize - lastEntryPos));
        }
        else
        {
            WriteU32(cur, 0, 0);
            WriteU16(cur, 4, (ushort)AfsBlockSize);
        }
        blocks.Add(cur);

        byte[] outBytes = new byte[blocks.Count * AfsBlockSize];
        for (int i = 0; i < blocks.Count; i++)
        {
            Buffer.BlockCopy(blocks[i], 0, outBytes, i * AfsBlockSize, AfsBlockSize);
        }
        return outBytes;
    }

    private static ushort PosixModeForRel(string relPosix, bool isDir)
    {
        string low = (relPosix ?? "").Trim('/').ToLowerInvariant();
        if (low == "artan/users/guest"
            || low.StartsWith("artan/users/guest/", StringComparison.Ordinal)
            || low == "data/apps"
            || low.StartsWith("data/apps/", StringComparison.Ordinal)
            || low == "data/logs"
            || low.StartsWith("data/logs/", StringComparison.Ordinal)
            || low == "data/temp"
            || low.StartsWith("data/temp/", StringComparison.Ordinal))
        {
            return isDir ? (ushort)0x1FF : (ushort)0x1B6; // 0o777 : 0o666
        }
        return isDir ? (ushort)0x1ED : (ushort)0x1A4; // 0o755 : 0o644
    }

    private sealed class PartitionBuilderState
    {
        public byte[] Part;
        public byte[] Bitmap;
        public int TotalBlocks;
        public int InodeTableStart;
        public int InodeCount;
        public int UsableEnd;
        public int NextDataBlk;
        public uint NextInodeNo;
        public long NowUtc;
        public bool SkipEfi;

        public void MarkBlock(int blk)
        {
            Bitmap[blk >> 3] |= (byte)(1 << (blk & 7));
        }

        public int AllocContiguous(int numBlocks)
        {
            if (numBlocks <= 0) return 0;
            if (NextDataBlk + numBlocks > UsableEnd)
            {
                throw new InvalidOperationException(
                    string.Format("AFS partition out of space (needed {0} blocks at {1}/{2})",
                        numBlocks, NextDataBlk, UsableEnd));
            }
            int start = NextDataBlk;
            for (int b = start; b < start + numBlocks; b++)
            {
                MarkBlock(b);
            }
            NextDataBlk += numBlocks;
            return start;
        }

        public void WriteInodeSlot(uint ino, byte[] encoded)
        {
            int blkOff = (int)(ino / (uint)AfsInodesPerBlock);
            int slot = (int)(ino % (uint)AfsInodesPerBlock);
            int byteOff = (InodeTableStart + blkOff) * AfsBlockSize + slot * AfsInodeSize;
            Buffer.BlockCopy(encoded, 0, Part, byteOff, AfsInodeSize);
        }

        public void BuildDirRecursive(string hostDir, string relPosix, uint dirIno)
        {
            List<DirEntrySpec> entries = new List<DirEntrySpec>();
            uint childDirCount = 0;

            string[] allItems = Directory.GetFileSystemEntries(hostDir);
            Array.Sort(allItems, delegate(string a, string b)
            {
                return string.Compare(Path.GetFileName(a).ToLowerInvariant(),
                    Path.GetFileName(b).ToLowerInvariant(), StringComparison.Ordinal);
            });

            for (int i = 0; i < allItems.Length; i++)
            {
                string childPath = allItems[i];
                string name = Path.GetFileName(childPath);
                if (SkipEfi)
                {
                    if (string.IsNullOrEmpty(relPosix) && string.Equals(name, "EFI", StringComparison.OrdinalIgnoreCase))
                        continue;
                    if (string.Equals(relPosix, "boot", StringComparison.OrdinalIgnoreCase) &&
                        string.Equals(name, "kernel.elf", StringComparison.OrdinalIgnoreCase))
                        continue;
                }

                string childRel = string.IsNullOrEmpty(relPosix) ? name : (relPosix + "/" + name);
                bool isDir = Directory.Exists(childPath);
                if (isDir)
                {
                    if (NextInodeNo >= (uint)InodeCount)
                        throw new InvalidOperationException("AFS partition out of inodes");
                    uint cIno = NextInodeNo++;
                    childDirCount++;
                    BuildDirRecursive(childPath, childRel, cIno);
                    entries.Add(new DirEntrySpec { InodeNo = cIno, Kind = (byte)InodeKindDir, Name = name });
                }
                else if (File.Exists(childPath))
                {
                    if (NextInodeNo >= (uint)InodeCount)
                        throw new InvalidOperationException("AFS partition out of inodes");
                    uint cIno = NextInodeNo++;
                    byte[] data = File.ReadAllBytes(childPath);
                    long mtime = ToUnixSeconds(File.GetLastWriteTimeUtc(childPath));
                    if (mtime <= 0) mtime = NowUtc;
                    ushort mode = PosixModeForRel(childRel, false);
                    uint flags;
                    byte[] payload;
                    if (data.Length <= AfsInlineCap)
                    {
                        flags = InodeFlagInline;
                        payload = new byte[128];
                        if (data.Length > 0) Buffer.BlockCopy(data, 0, payload, 0, data.Length);
                    }
                    else
                    {
                        flags = 0;
                        int numBlks = (data.Length + AfsBlockSize - 1) / AfsBlockSize;
                        int phys = AllocContiguous(numBlks);
                        Buffer.BlockCopy(data, 0, Part, phys * AfsBlockSize, data.Length);
                        payload = PackSingleDirectExtent(0, (uint)numBlks, (ulong)phys);
                    }

                    byte[] enc = EncodeInode(
                        cIno, InodeKindFile, mode, 0, 0, 1, flags,
                        (ulong)data.Length, mtime, mtime, mtime, 0, payload);
                    WriteInodeSlot(cIno, enc);
                    entries.Add(new DirEntrySpec { InodeNo = cIno, Kind = (byte)InodeKindFile, Name = name });
                }
            }

            byte[] dirBytes = PackDirectoryBlocks(entries);
            int dirBlks = dirBytes.Length / AfsBlockSize;
            int dirPhys = AllocContiguous(dirBlks);
            Buffer.BlockCopy(dirBytes, 0, Part, dirPhys * AfsBlockSize, dirBytes.Length);

            ushort dMode = PosixModeForRel(relPosix, true);
            byte[] encDir = EncodeInode(
                dirIno, InodeKindDir, dMode, 0, 0, 2u + childDirCount, 0,
                (ulong)dirBytes.Length, NowUtc, NowUtc, NowUtc, 0,
                PackSingleDirectExtent(0, (uint)dirBlks, (ulong)dirPhys));
            WriteInodeSlot(dirIno, encDir);
        }
    }

    public static byte[] BuildRawAfsPartition(string sourceDir, int sectorCount, string label, bool skipEfi)
    {
        long partBytesLong = (long)sectorCount * SectorSize;
        if (partBytesLong > int.MaxValue)
            throw new ArgumentOutOfRangeException("sectorCount", "AFS partition exceeds 2 GiB.");
        int partBytes = (int)partBytesLong;
        int totalBlocks = partBytes / AfsBlockSize;
        if (totalBlocks < 64)
            throw new InvalidOperationException("AFS partition too small");

        int journalStart = 1;
        int journalBlocks = AfsDefaultJournalBlocks;
        int bitmapStart = journalStart + journalBlocks;
        int bitsPerBlk = AfsBlockSize * 8;
        int bitmapBlocks = Math.Max(1, (totalBlocks + bitsPerBlk - 1) / bitsPerBlk);
        int inodeTableStart = bitmapStart + bitmapBlocks;

        int desiredInodes = Math.Max(64, Math.Min(16384, totalBlocks / 4));
        int inodeBlocks = (desiredInodes + AfsInodesPerBlock - 1) / AfsInodesPerBlock;
        int inodeCount = inodeBlocks * AfsInodesPerBlock;
        int dataStart = inodeTableStart + inodeBlocks;
        int usableEnd = totalBlocks - 1;

        PartitionBuilderState st = new PartitionBuilderState();
        st.Part = new byte[partBytes];
        st.Bitmap = new byte[bitmapBlocks * AfsBlockSize];
        st.TotalBlocks = totalBlocks;
        st.InodeTableStart = inodeTableStart;
        st.InodeCount = inodeCount;
        st.UsableEnd = usableEnd;
        st.NextDataBlk = dataStart;
        st.NextInodeNo = 2;
        st.NowUtc = ToUnixSeconds(DateTime.UtcNow);
        st.SkipEfi = skipEfi;

        for (int b = 0; b < dataStart; b++) st.MarkBlock(b);
        st.MarkBlock(totalBlocks - 1);

        st.BuildDirRecursive(sourceDir, "", 1);

        // Write empty WAL journal header at journalStart
        byte[] jhdr = new byte[AfsBlockSize];
        Buffer.BlockCopy(AfsJournalMagic, 0, jhdr, 0, 8);
        WriteU64(jhdr, 8, 1);
        WriteU32(jhdr, 16, JournalStateEmpty);
        WriteU32(jhdr, 20, 0);
        WriteU32(jhdr, 148, Crc32(jhdr, 0, 148));
        Buffer.BlockCopy(jhdr, 0, st.Part, journalStart * AfsBlockSize, AfsBlockSize);

        // Write block allocation bitmap
        Buffer.BlockCopy(st.Bitmap, 0, st.Part, bitmapStart * AfsBlockSize, st.Bitmap.Length);

        ulong freeBlocks = (ulong)Math.Max(0, usableEnd - st.NextDataBlk);
        uint freeInodes = (uint)Math.Max(0, inodeCount - (int)st.NextInodeNo);
        byte[] volUuid = Guid.NewGuid().ToByteArray();

        byte[] sb = EncodeSuperblock(
            (ulong)totalBlocks,
            (ulong)journalStart,
            (uint)journalBlocks,
            (uint)bitmapBlocks,
            (ulong)bitmapStart,
            (ulong)inodeTableStart,
            (uint)inodeCount,
            1u,
            (ulong)dataStart,
            freeBlocks,
            freeInodes,
            AfsFlagClean,
            1UL,
            volUuid,
            st.NowUtc,
            label,
            st.NowUtc);

        // Primary superblock at block 0 and backup superblock at last block
        Buffer.BlockCopy(sb, 0, st.Part, 0, AfsBlockSize);
        Buffer.BlockCopy(sb, 0, st.Part, (totalBlocks - 1) * AfsBlockSize, AfsBlockSize);
        return st.Part;
    }

    public static long[] StageFactoryRecoveryDir(string cleanRootDir, string recoveryStageDir, string version)
    {
        if (string.IsNullOrEmpty(version)) version = "1.0.0.2701";
        if (Directory.Exists(recoveryStageDir))
        {
            Directory.Delete(recoveryStageDir, true);
        }

        string factoryDir = Path.Combine(recoveryStageDir, "factory");
        Directory.CreateDirectory(Path.Combine(factoryDir, "Data", "System"));
        Directory.CreateDirectory(Path.Combine(factoryDir, "Data", "Apps"));
        Directory.CreateDirectory(Path.Combine(factoryDir, "Data", "Artan"));
        Directory.CreateDirectory(Path.Combine(factoryDir, "Boot"));
        Directory.CreateDirectory(Path.Combine(recoveryStageDir, "snapshots"));
        Directory.CreateDirectory(Path.Combine(recoveryStageDir, "updates"));

        long fileCount = 0;
        long totalBytes = 0;

        CopyTree(Path.Combine(cleanRootDir, "System"), Path.Combine(factoryDir, "System"), true, ref fileCount, ref totalBytes);
        CopyTree(Path.Combine(cleanRootDir, "Artan"), Path.Combine(factoryDir, "Artan"), false, ref fileCount, ref totalBytes);
        CopyTree(Path.Combine(cleanRootDir, "Data"), Path.Combine(factoryDir, "Data"), true, ref fileCount, ref totalBytes);

        string bootCfg = Path.Combine(cleanRootDir, "Boot", "boot.cfg");
        if (File.Exists(bootCfg))
        {
            string dstBootCfg = Path.Combine(factoryDir, "Boot", "boot.cfg");
            File.Copy(bootCfg, dstBootCfg, true);
            fileCount++;
            totalBytes += new FileInfo(bootCfg).Length;
        }

        string manifest = string.Format(
            "# Artan OS Factory Recovery Manifest\nversion={0}\ncreated_utc={1}\nfiles={2}\nbytes={3}\n",
            version, ToUnixSeconds(DateTime.UtcNow), fileCount, totalBytes);
        File.WriteAllText(Path.Combine(factoryDir, "manifest.cfg"), manifest, Utf8NoBom);

        return new long[] { fileCount, totalBytes };
    }

    private static void CopyTree(string srcSub, string dstSub, bool skipLogs, ref long fileCount, ref long totalBytes)
    {
        if (!Directory.Exists(srcSub)) return;
        Directory.CreateDirectory(dstSub);

        string[] items = Directory.GetFileSystemEntries(srcSub);
        Array.Sort(items, delegate(string a, string b)
        {
            return string.Compare(Path.GetFileName(a).ToLowerInvariant(),
                Path.GetFileName(b).ToLowerInvariant(), StringComparison.Ordinal);
        });

        for (int i = 0; i < items.Length; i++)
        {
            string item = items[i];
            string name = Path.GetFileName(item);
            string low = name.ToLowerInvariant();
            if (skipLogs && (low == "logs" || low == "temp")) continue;

            string tgt = Path.Combine(dstSub, name);
            if (Directory.Exists(item))
            {
                CopyTree(item, tgt, false, ref fileCount, ref totalBytes);
            }
            else if (File.Exists(item))
            {
                string parent = Path.GetDirectoryName(tgt);
                if (!string.IsNullOrEmpty(parent)) Directory.CreateDirectory(parent);
                File.Copy(item, tgt, true);
                fileCount++;
                totalBytes += new FileInfo(item).Length;
            }
        }
    }

    public static void BuildHybridDisk(byte[] efiPartitionBytes, string rootDir, string outputImagePath, string recoveryDir)
    {
        int expectedEfiBytes = EfiSectors * SectorSize;
        if (efiPartitionBytes == null || efiPartitionBytes.Length != expectedEfiBytes)
        {
            throw new ArgumentException(
                string.Format("efiPartitionBytes must be exactly {0} bytes ({1} sectors).", expectedEfiBytes, EfiSectors),
                "efiPartitionBytes");
        }

        byte[] afsPart = BuildRawAfsPartition(rootDir, AfsSectors, "ARTAN_OS", true);
        byte[] recPart;

        if (!string.IsNullOrEmpty(recoveryDir) && Directory.Exists(recoveryDir))
        {
            recPart = BuildRawAfsPartition(recoveryDir, RecoverySectors, RecoveryLabel, false);
        }
        else
        {
            string tmpRec = Path.Combine(Path.GetTempPath(), "artan_rec_" + Guid.NewGuid().ToString("N"));
            try
            {
                StageFactoryRecoveryDir(rootDir, tmpRec, "1.0.0.2701");
                recPart = BuildRawAfsPartition(tmpRec, RecoverySectors, RecoveryLabel, false);
            }
            finally
            {
                try { if (Directory.Exists(tmpRec)) Directory.Delete(tmpRec, true); } catch { }
            }
        }

        byte[] mbr = new byte[SectorSize];
        WriteMbrPartitionEntry(mbr, 0, 0x80, 0xEF, (uint)EfiStartLba, (uint)EfiSectors);
        WriteMbrPartitionEntry(mbr, 1, 0x00, 0x83, (uint)AfsStartLba, (uint)AfsSectors);
        WriteMbrPartitionEntry(mbr, 2, 0x00, RecoveryPartType, (uint)RecoveryStartLba, (uint)RecoverySectors);
        mbr[510] = 0x55;
        mbr[511] = 0xAA;

        string parent = Path.GetDirectoryName(outputImagePath);
        if (!string.IsNullOrEmpty(parent)) Directory.CreateDirectory(parent);

        long totalBytes = (long)TotalImageSectors * SectorSize;
        using (FileStream fs = new FileStream(outputImagePath, FileMode.Create, FileAccess.Write, FileShare.None))
        {
            fs.SetLength(totalBytes);
            fs.Seek(0, SeekOrigin.Begin);
            fs.Write(mbr, 0, mbr.Length);

            fs.Seek((long)EfiStartLba * SectorSize, SeekOrigin.Begin);
            fs.Write(efiPartitionBytes, 0, efiPartitionBytes.Length);

            fs.Seek((long)AfsStartLba * SectorSize, SeekOrigin.Begin);
            fs.Write(afsPart, 0, afsPart.Length);

            fs.Seek((long)RecoveryStartLba * SectorSize, SeekOrigin.Begin);
            fs.Write(recPart, 0, recPart.Length);
        }
    }

    // ========================================================================
    // Read-only AFS + WAL replay parser for preserving user files & snapshots
    // ========================================================================
    private sealed class ParsedInode
    {
        public uint Ino;
        public ushort Kind;
        public uint Flags;
        public ulong Size;
        public ulong Indirect;
        public byte[] Payload;
    }

    private sealed class AfsReader
    {
        private readonly byte[] _raw;
        public ulong TotalBlocks;
        public ulong JournalStart;
        public uint JournalBlocks;
        public ulong InodeTableStart;
        public uint InodeCount;
        public uint RootInode;

        public AfsReader(byte[] raw)
        {
            _raw = raw;
            if (raw.Length < AfsBlockSize * 32 || !BytesMatch(raw, 0, AfsMagic))
                throw new InvalidDataException("Not an AFS partition");
            ParseSuperblock();
            ReplayWalIfNeeded();
        }

        private void ParseSuperblock()
        {
            int off = 0;
            if (Crc32(_raw, 0, 160) != ReadU32(_raw, 160))
            {
                int totalB = _raw.Length / AfsBlockSize;
                off = (totalB - 1) * AfsBlockSize;
                if (Crc32(_raw, off, 160) != ReadU32(_raw, off + 160))
                    throw new InvalidDataException("Corrupt AFS superblock");
            }
            TotalBlocks = ReadU64(_raw, off + 16);
            JournalStart = ReadU64(_raw, off + 24);
            JournalBlocks = ReadU32(_raw, off + 32);
            InodeTableStart = ReadU64(_raw, off + 48);
            InodeCount = ReadU32(_raw, off + 56);
            RootInode = ReadU32(_raw, off + 60);
        }

        private void ReplayWalIfNeeded()
        {
            long jOffLong = (long)JournalStart * AfsBlockSize;
            if (jOffLong < 0 || jOffLong + AfsBlockSize > _raw.Length) return;
            int jOff = (int)jOffLong;
            if (!BytesMatch(_raw, jOff, AfsJournalMagic)) return;

            uint state = ReadU32(_raw, jOff + 16);
            uint count = ReadU32(_raw, jOff + 20);
            if (state != JournalStateCommitted || count == 0) return;
            if (Crc32(_raw, jOff, 148) != ReadU32(_raw, jOff + 148)) return;

            uint expectedCrc = ReadU32(_raw, jOff + 144);
            if (count > 15) return;
            if ((long)(JournalStart + 1 + count) * AfsBlockSize > _raw.Length) return;

            ulong[] targets = new ulong[count];
            for (int i = 0; i < (int)count; i++)
            {
                targets[i] = ReadU64(_raw, jOff + 24 + i * 8);
            }

            byte[] payload = new byte[count * AfsBlockSize];
            for (int i = 0; i < (int)count; i++)
            {
                int srcOff = (int)((JournalStart + 1UL + (ulong)i) * (ulong)AfsBlockSize);
                Buffer.BlockCopy(_raw, srcOff, payload, i * AfsBlockSize, AfsBlockSize);
            }

            if (Crc32(payload, 0, payload.Length) != expectedCrc) return;

            for (int i = 0; i < (int)count; i++)
            {
                if (targets[i] < TotalBlocks)
                {
                    int dstOff = (int)(targets[i] * (ulong)AfsBlockSize);
                    if (dstOff >= 0 && dstOff + AfsBlockSize <= _raw.Length)
                    {
                        Buffer.BlockCopy(payload, i * AfsBlockSize, _raw, dstOff, AfsBlockSize);
                    }
                }
            }
            ParseSuperblock();
        }

        public ParsedInode ReadInode(uint ino)
        {
            if (ino == 0 || ino >= InodeCount) return null;
            ulong blkIdx = InodeTableStart + (ino / (uint)AfsInodesPerBlock);
            int slot = (int)(ino % (uint)AfsInodesPerBlock);
            long recOffLong = (long)blkIdx * AfsBlockSize + slot * AfsInodeSize;
            if (recOffLong < 0 || recOffLong + AfsInodeSize > _raw.Length) return null;
            int recOff = (int)recOffLong;

            ushort kind = ReadU16(_raw, recOff + 4);
            if (kind == InodeKindFree) return null;
            if (Crc32(_raw, recOff, 252) != ReadU32(_raw, recOff + 252)) return null;

            byte[] payload = new byte[128];
            Buffer.BlockCopy(_raw, recOff + 64, payload, 0, 128);
            return new ParsedInode
            {
                Ino = ino,
                Kind = kind,
                Flags = ReadU32(_raw, recOff + 20),
                Size = ReadU64(_raw, recOff + 24),
                Indirect = ReadU64(_raw, recOff + 56),
                Payload = payload
            };
        }

        public byte[] ReadData(ParsedInode inode)
        {
            if (inode == null || inode.Size == 0) return new byte[0];
            int size = (int)inode.Size;
            if ((inode.Flags & InodeFlagInline) != 0)
            {
                int take = Math.Min(size, AfsInlineCap);
                byte[] inlineOut = new byte[take];
                Buffer.BlockCopy(inode.Payload, 0, inlineOut, 0, take);
                return inlineOut;
            }

            List<Tuple<uint, uint, ulong>> extents = new List<Tuple<uint, uint, ulong>>();
            for (int i = 0; i < 8; i++)
            {
                uint lb = ReadU32(inode.Payload, i * 16);
                uint cnt = ReadU32(inode.Payload, i * 16 + 4);
                ulong pb = ReadU64(inode.Payload, i * 16 + 8);
                if (cnt > 0 && pb > 0) extents.Add(Tuple.Create(lb, cnt, pb));
            }

            if (inode.Indirect > 0 && inode.Indirect < TotalBlocks)
            {
                int ibOff = (int)(inode.Indirect * (ulong)AfsBlockSize);
                if (ibOff >= 0 && ibOff + AfsBlockSize <= _raw.Length)
                {
                    uint cnt = Math.Min(255u, ReadU32(_raw, ibOff));
                    for (int i = 0; i < (int)cnt; i++)
                    {
                        uint lb = ReadU32(_raw, ibOff + 16 + i * 16);
                        uint bc = ReadU32(_raw, ibOff + 16 + i * 16 + 4);
                        ulong pb = ReadU64(_raw, ibOff + 16 + i * 16 + 8);
                        if (bc > 0 && pb > 0) extents.Add(Tuple.Create(lb, bc, pb));
                    }
                }
            }

            byte[] outBytes = new byte[size];
            for (int i = 0; i < extents.Count; i++)
            {
                long dstOffLong = (long)extents[i].Item1 * AfsBlockSize;
                if (dstOffLong >= size) continue;
                int dstOff = (int)dstOffLong;
                int take = (int)Math.Min((long)(size - dstOff), (long)extents[i].Item2 * AfsBlockSize);
                long srcOffLong = (long)extents[i].Item3 * AfsBlockSize;
                if (srcOffLong >= 0 && srcOffLong + take <= _raw.Length)
                {
                    Buffer.BlockCopy(_raw, (int)srcOffLong, outBytes, dstOff, take);
                }
            }
            return outBytes;
        }

        public List<DirEntrySpec> ListDir(uint dirIno)
        {
            List<DirEntrySpec> list = new List<DirEntrySpec>();
            ParsedInode inode = ReadInode(dirIno);
            if (inode == null || inode.Kind != InodeKindDir) return list;
            byte[] data = ReadData(inode);
            int pos = 0;
            while (pos + 8 <= data.Length)
            {
                uint ino = ReadU32(data, pos);
                ushort recLen = ReadU16(data, pos + 4);
                byte nlen = data[pos + 6];
                byte kind = data[pos + 7];
                if (recLen < 8 || pos + recLen > data.Length) break;
                if (ino != 0 && nlen > 0 && 8 + nlen <= recLen)
                {
                    string name = Encoding.UTF8.GetString(data, pos + 8, nlen);
                    list.Add(new DirEntrySpec { InodeNo = ino, Kind = kind, Name = name });
                }
                pos += recLen;
            }
            return list;
        }

        public uint? ResolveDir(string relPath)
        {
            uint cur = RootInode;
            string[] parts = (relPath ?? "").Replace('\\', '/').Split(new char[] { '/' }, StringSplitOptions.RemoveEmptyEntries);
            for (int i = 0; i < parts.Length; i++)
            {
                string part = parts[i];
                List<DirEntrySpec> entries = ListDir(cur);
                DirEntrySpec hit = null;
                for (int j = 0; j < entries.Count; j++)
                {
                    if (entries[j].Kind == InodeKindDir && string.Equals(entries[j].Name, part, StringComparison.Ordinal))
                    {
                        hit = entries[j];
                        break;
                    }
                }
                if (hit == null)
                {
                    for (int j = 0; j < entries.Count; j++)
                    {
                        if (entries[j].Kind == InodeKindDir && string.Equals(entries[j].Name, part, StringComparison.OrdinalIgnoreCase))
                        {
                            hit = entries[j];
                            break;
                        }
                    }
                }
                if (hit == null) return null;
                cur = hit.InodeNo;
            }
            return cur;
        }

        public int ExtractTree(uint dirIno, string dstDir)
        {
            Directory.CreateDirectory(dstDir);
            int count = 0;
            List<DirEntrySpec> entries = ListDir(dirIno);
            for (int i = 0; i < entries.Count; i++)
            {
                DirEntrySpec e = entries[i];
                if (e.Name == "." || e.Name == "..") continue;
                string target = Path.Combine(dstDir, e.Name);
                if (e.Kind == InodeKindDir)
                {
                    count += ExtractTree(e.InodeNo, target);
                }
                else if (e.Kind == InodeKindFile)
                {
                    ParsedInode inode = ReadInode(e.InodeNo);
                    if (inode != null)
                    {
                        File.WriteAllBytes(target, ReadData(inode));
                        count++;
                    }
                }
            }
            return count;
        }
    }

    private static string ReadAfsLabel(FileStream fs, long byteOff)
    {
        byte[] buf = new byte[32];
        fs.Seek(byteOff + 120, SeekOrigin.Begin);
        int read = fs.Read(buf, 0, 32);
        int len = read;
        for (int i = 0; i < read; i++)
        {
            if (buf[i] == 0) { len = i; break; }
        }
        return Encoding.UTF8.GetString(buf, 0, len).Trim();
    }

    private static bool TryFindPartitionSpan(string imagePath, bool findRecovery, out long byteOff, out long byteLen)
    {
        byteOff = 0;
        byteLen = 0;
        if (!File.Exists(imagePath)) return false;

        using (FileStream fs = new FileStream(imagePath, FileMode.Open, FileAccess.Read, FileShare.Read))
        {
            long imgLen = fs.Length;
            if (imgLen < SectorSize) return false;
            byte[] mbr = new byte[SectorSize];
            fs.Read(mbr, 0, SectorSize);

            if (mbr[510] == 0x55 && mbr[511] == 0xAA)
            {
                byte[] magicBuf = new byte[8];
                for (int slot = 0; slot < 4; slot++)
                {
                    int off = 0x1BE + slot * 16;
                    byte ptype = mbr[off + 4];
                    uint startLba = ReadU32(mbr, off + 8);
                    uint secCnt = ReadU32(mbr, off + 12);
                    if (ptype == 0 || startLba == 0 || secCnt == 0) continue;

                    long pOff = (long)startLba * SectorSize;
                    long pLen = (long)secCnt * SectorSize;
                    if (pOff + AfsBlockSize > imgLen) continue;

                    fs.Seek(pOff, SeekOrigin.Begin);
                    fs.Read(magicBuf, 0, 8);
                    if (!BytesMatch(magicBuf, 0, AfsMagic)) continue;

                    string lbl = ReadAfsLabel(fs, pOff).ToUpperInvariant();
                    bool isRec = (ptype == RecoveryPartType) || (lbl == RecoveryLabel);
                    if (findRecovery)
                    {
                        if (isRec)
                        {
                            byteOff = pOff;
                            byteLen = Math.Min(pLen, imgLen - pOff);
                            return true;
                        }
                    }
                    else
                    {
                        if (!isRec)
                        {
                            byteOff = pOff;
                            byteLen = Math.Min(pLen, imgLen - pOff);
                            return true;
                        }
                    }
                }
            }

            if (!findRecovery && imgLen >= AfsBlockSize && BytesMatch(mbr, 0, AfsMagic))
            {
                byteOff = 0;
                byteLen = imgLen;
                return true;
            }
        }
        return false;
    }

    private static byte[] ReadSpan(string imagePath, long byteOff, long byteLen)
    {
        byte[] buf = new byte[(int)byteLen];
        using (FileStream fs = new FileStream(imagePath, FileMode.Open, FileAccess.Read, FileShare.Read))
        {
            fs.Seek(byteOff, SeekOrigin.Begin);
            int total = 0;
            while (total < buf.Length)
            {
                int n = fs.Read(buf, total, buf.Length - total);
                if (n <= 0) break;
                total += n;
            }
        }
        return buf;
    }

    public static bool HasAfsPartition(string imagePath)
    {
        long off;
        long len;
        return TryFindPartitionSpan(imagePath, false, out off, out len);
    }

    /// <summary>
    /// Extracts persistent subtrees from an AFS partition. Returns -1 when no AFS partition
    /// is present so the caller can fall back to `FatDiskBuilder.PreserveSubtrees` for legacy disks.
    /// </summary>
    public static int PreserveSubtrees(string imagePath, string destRoot, string[] subtrees)
    {
        long byteOff;
        long byteLen;
        if (!TryFindPartitionSpan(imagePath, false, out byteOff, out byteLen))
        {
            return -1;
        }

        try
        {
            AfsReader reader = new AfsReader(ReadSpan(imagePath, byteOff, byteLen));
            int preserved = 0;
            for (int i = 0; i < subtrees.Length; i++)
            {
                string rel = (subtrees[i] ?? "").Replace('\\', '/').Trim('/');
                if (string.IsNullOrEmpty(rel)) continue;
                uint? dirIno = reader.ResolveDir(rel);
                if (dirIno.HasValue)
                {
                    string dst = Path.Combine(destRoot, rel.Replace('/', Path.DirectorySeparatorChar));
                    preserved += reader.ExtractTree(dirIno.Value, dst);
                }
            }
            return preserved;
        }
        catch
        {
            return 0;
        }
    }

    public static int PreserveRecoverySnapshots(string imagePath, string destRecoveryDir)
    {
        long byteOff;
        long byteLen;
        if (!TryFindPartitionSpan(imagePath, true, out byteOff, out byteLen))
        {
            return 0;
        }

        try
        {
            AfsReader reader = new AfsReader(ReadSpan(imagePath, byteOff, byteLen));
            uint? dirIno = reader.ResolveDir("snapshots");
            if (!dirIno.HasValue) return 0;
            return reader.ExtractTree(dirIno.Value, Path.Combine(destRecoveryDir, "snapshots"));
        }
        catch
        {
            return 0;
        }
    }
}
