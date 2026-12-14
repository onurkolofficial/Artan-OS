using System;
using System.Collections.Generic;
using System.IO;
using System.Text;

/// <summary>
/// Zero-dependency .NET packager for Artan OS single-file *.artapp v1 containers.
/// Produces byte-for-byte identical binaries verified by shared/src/artapp.rs.
/// </summary>
public static class ArtAppPacker
{
    public const ushort SectionManifest = 1;
    public const ushort SectionElf64    = 2;
    public const ushort SectionIconPng  = 3;
    public const ushort SectionAssets         = 4;
    public const ushort SectionLocales        = 5;
    public const ushort SectionInstallPayload = 6;

    public const uint FlagInstaller = 1u << 0;

    private static readonly byte[] Magic = new byte[] {
        (byte)'A', (byte)'R', (byte)'T', (byte)'A', (byte)'P', (byte)'P', 0, 1
    };

    public static uint Crc32(byte[] data, int offset, int count)
    {
        uint crc = 0xFFFFFFFFu;
        int end = offset + count;
        for (int i = offset; i < end; i++)
        {
            crc ^= data[i];
            for (int b = 0; b < 8; b++)
            {
                uint mask = (uint)(-(int)(crc & 1u));
                crc = (crc >> 1) ^ (0xEDB88320u & mask);
            }
        }
        return ~crc;
    }

    private static int Align8(int n)
    {
        return (n + 7) & ~7;
    }

    private static void WriteU16(byte[] buf, int off, ushort val)
    {
        buf[off]     = (byte)(val & 0xFF);
        buf[off + 1] = (byte)((val >> 8) & 0xFF);
    }

    private static void WriteU32(byte[] buf, int off, uint val)
    {
        buf[off]     = (byte)(val & 0xFF);
        buf[off + 1] = (byte)((val >> 8) & 0xFF);
        buf[off + 2] = (byte)((val >> 16) & 0xFF);
        buf[off + 3] = (byte)((val >> 24) & 0xFF);
    }

    private static void WriteU64(byte[] buf, int off, ulong val)
    {
        WriteU32(buf, off, (uint)(val & 0xFFFFFFFFUL));
        WriteU32(buf, off + 4, (uint)(val >> 32));
    }

    /// <summary>
    /// Builds a multi-locale UTF-8 .artloc bundle (`@@locale=...`) from all *.artloc files in localesDir.
    /// Returns null if localesDir is empty, missing, or contains no .artloc files.
    /// </summary>
    public static byte[] BuildLocalesBundle(string localesDir)
    {
        if (string.IsNullOrEmpty(localesDir))
        {
            return null;
        }
        if (File.Exists(localesDir))
        {
            return File.ReadAllBytes(localesDir);
        }
        if (!Directory.Exists(localesDir))
        {
            return null;
        }
        string[] files = Directory.GetFiles(localesDir, "*.artloc");
        if (files.Length == 0)
        {
            return null;
        }
        Array.Sort(files, StringComparer.OrdinalIgnoreCase);
        var sb = new StringBuilder();
        foreach (string f in files)
        {
            string text = File.ReadAllText(f, Encoding.UTF8);
            string locCode = Path.GetFileNameWithoutExtension(f);
            using (var sr = new StringReader(text))
            {
                string line;
                while ((line = sr.ReadLine()) != null)
                {
                    string t = line.Trim();
                    if (t.StartsWith("@locale=", StringComparison.Ordinal))
                    {
                        string parsed = t.Substring(8).Trim().Trim('"');
                        if (!string.IsNullOrEmpty(parsed))
                        {
                            locCode = parsed;
                        }
                        break;
                    }
                    if (t.StartsWith("[", StringComparison.Ordinal))
                    {
                        break;
                    }
                }
            }
            sb.Append("@@locale=").Append(locCode).Append('\n');
            sb.Append(text.Replace("\r\n", "\n"));
            if (!text.EndsWith("\n", StringComparison.Ordinal))
            {
                sb.Append('\n');
            }
        }
        return new UTF8Encoding(false).GetBytes(sb.ToString());
    }

    /// <summary>
    /// Packs a manifest, static x86_64 ELF64 binary, and optional PNG icon into outPath (.artapp).
    /// Returns the total written byte count.
    /// </summary>
    public static int Pack(string manifestPath, string elfPath, string iconPath, string outPath)
    {
        return Pack(manifestPath, elfPath, iconPath, "", outPath);
    }

    /// <summary>
    /// Packs a manifest, static x86_64 ELF64 binary, optional PNG icon, and optional .artloc locales folder/file into outPath (.artapp).
    /// Returns the total written byte count.
    /// </summary>
    public static int Pack(string manifestPath, string elfPath, string iconPath, string localesDir, string outPath)
    {
        byte[] manifestData = File.ReadAllBytes(manifestPath);
        byte[] elfData = File.ReadAllBytes(elfPath);
        if (elfData.Length < 4 || elfData[0] != 0x7F || elfData[1] != (byte)'E' || elfData[2] != (byte)'L' || elfData[3] != (byte)'F')
        {
            throw new InvalidOperationException("Input ELF is not a valid ELF64 binary: " + elfPath);
        }

        var sections = new List<Tuple<ushort, byte[]>>();
        sections.Add(Tuple.Create(SectionManifest, manifestData));
        sections.Add(Tuple.Create(SectionElf64, elfData));

        if (!string.IsNullOrEmpty(iconPath) && File.Exists(iconPath))
        {
            sections.Add(Tuple.Create(SectionIconPng, File.ReadAllBytes(iconPath)));
        }

        byte[] localesBundle = BuildLocalesBundle(localesDir);
        if (localesBundle != null && localesBundle.Length > 0)
        {
            sections.Add(Tuple.Create(SectionLocales, localesBundle));
        }

        return WriteContainer(sections, 0u, outPath);
    }

    /// <summary>
    /// Packs a self-contained Setup/Installer *.artapp (Windows setup.exe style) embedding the
    /// runnable inner *.artapp inside SectionInstallPayload with FlagInstaller set.
    /// </summary>
    public static int PackInstaller(string manifestPath, string innerArtAppPath, string iconPath, string outSetupPath)
    {
        byte[] manifestData = File.ReadAllBytes(manifestPath);
        byte[] innerPayload = File.ReadAllBytes(innerArtAppPath);
        if (innerPayload.Length < 32 || innerPayload[0] != (byte)'A' || innerPayload[1] != (byte)'R' || innerPayload[2] != (byte)'T')
        {
            throw new InvalidOperationException("Inner payload is not a valid .artapp package: " + innerArtAppPath);
        }

        var sections = new List<Tuple<ushort, byte[]>>();
        sections.Add(Tuple.Create(SectionManifest, manifestData));
        sections.Add(Tuple.Create(SectionInstallPayload, innerPayload));

        if (!string.IsNullOrEmpty(iconPath) && File.Exists(iconPath))
        {
            sections.Add(Tuple.Create(SectionIconPng, File.ReadAllBytes(iconPath)));
        }

        return WriteContainer(sections, FlagInstaller, outSetupPath);
    }

    private static int WriteContainer(List<Tuple<ushort, byte[]>> sections, uint headerFlags, string outPath)
    {
        const int HeaderSize = 32;
        const int SectionEntrySize = 32;
        int dirEnd = HeaderSize + sections.Count * SectionEntrySize;
        int cursor = Align8(dirEnd);

        var offsets = new int[sections.Count];
        for (int i = 0; i < sections.Count; i++)
        {
            offsets[i] = cursor;
            cursor = Align8(cursor + sections[i].Item2.Length);
        }

        int totalSize = cursor;
        byte[] buf = new byte[totalSize];

        for (int i = 0; i < sections.Count; i++)
        {
            ushort kind = sections[i].Item1;
            byte[] payload = sections[i].Item2;
            int secOff = HeaderSize + i * SectionEntrySize;
            uint secCrc = Crc32(payload, 0, payload.Length);

            WriteU16(buf, secOff + 0, kind);
            WriteU16(buf, secOff + 2, 0);
            WriteU32(buf, secOff + 4, 0);
            WriteU64(buf, secOff + 8, (ulong)offsets[i]);
            WriteU64(buf, secOff + 16, (ulong)payload.Length);
            WriteU32(buf, secOff + 24, secCrc);
            WriteU32(buf, secOff + 28, 0);

            Buffer.BlockCopy(payload, 0, buf, offsets[i], payload.Length);
        }

        uint payloadCrc = Crc32(buf, HeaderSize, totalSize - HeaderSize);

        Buffer.BlockCopy(Magic, 0, buf, 0, 8);
        WriteU16(buf, 8, 1);                      // version = 1
        WriteU16(buf, 10, 1);                     // arch = x86_64
        WriteU32(buf, 12, (uint)sections.Count);  // section_count
        WriteU64(buf, 16, (ulong)totalSize);      // total_size
        WriteU32(buf, 24, payloadCrc);            // payload_crc32
        WriteU32(buf, 28, headerFlags);           // flags (0 = runnable, 1 = installer)

        string parent = Path.GetDirectoryName(outPath);
        if (!string.IsNullOrEmpty(parent))
        {
            Directory.CreateDirectory(parent);
        }
        File.WriteAllBytes(outPath, buf);
        return totalSize;
    }
}
