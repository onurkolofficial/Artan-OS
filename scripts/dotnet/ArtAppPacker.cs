using System;
using System.Collections.Generic;
using System.IO;
using System.Numerics;
using System.Security.Cryptography;
using System.Text;

/// <summary>
/// Zero-dependency .NET packager for Artan OS single-file *.artapp v1 containers.
/// Produces byte-for-byte identical CRC32 + RFC 8032 Ed25519 signed binaries matching
/// scripts/lib/artapp_packer.py, verified by shared/src/artapp.rs and kernel/src/crypto/pkg_sign.rs.
/// </summary>
public static class ArtAppPacker
{
    public const ushort SectionManifest       = 1;
    public const ushort SectionElf64          = 2;
    public const ushort SectionIconPng        = 3;
    public const ushort SectionAssets         = 4;
    public const ushort SectionLocales        = 5;
    public const ushort SectionInstallPayload = 6;
    public const ushort SectionSignature      = 7;

    public const uint FlagInstaller = 1u << 0;
    public const uint FlagSigned    = 1u << 1;

    private static readonly byte[] Magic = new byte[] {
        (byte)'A', (byte)'R', (byte)'T', (byte)'A', (byte)'P', (byte)'P', 0, 1
    };

    private static readonly byte[] SigningDomain = Encoding.ASCII.GetBytes("ARTAPP-ED25519-V1\0");

    private static readonly byte[] DefaultSigningSeed = ComputeSha256(
        Encoding.ASCII.GetBytes("Artan OS 1.0 Official Ed25519 Signing Key")
    );

    // ========================================================================
    // Pure-.NET RFC 8032 Ed25519 Signer (System.Numerics.BigInteger)
    // ========================================================================
    private static readonly BigInteger EdP = (BigInteger.One << 255) - 19;
    private static readonly BigInteger EdL = (BigInteger.One << 252) + BigInteger.Parse("27742317777372353535851937790883648493");
    private static readonly BigInteger EdD = ModP(new BigInteger(-121665) * BigInteger.ModPow(121666, EdP - 2, EdP));
    private static readonly BigInteger EdD2 = ModP(EdD * 2);
    private static readonly BigInteger[] EdBase = ComputeEdBase();

    private static BigInteger ModP(BigInteger v)
    {
        BigInteger r = v % EdP;
        return r.Sign < 0 ? r + EdP : r;
    }

    private static BigInteger ModL(BigInteger v)
    {
        BigInteger r = v % EdL;
        return r.Sign < 0 ? r + EdL : r;
    }

    private static BigInteger FromLeUnsigned(byte[] b)
    {
        byte[] ext = new byte[b.Length + 1];
        Buffer.BlockCopy(b, 0, ext, 0, b.Length);
        return new BigInteger(ext);
    }

    private static byte[] ToLe32(BigInteger v)
    {
        byte[] raw = v.ToByteArray();
        byte[] out32 = new byte[32];
        int copy = Math.Min(32, raw.Length);
        Buffer.BlockCopy(raw, 0, out32, 0, copy);
        return out32;
    }

    private static BigInteger[] ComputeEdBase()
    {
        BigInteger by = ModP(new BigInteger(4) * BigInteger.ModPow(5, EdP - 2, EdP));
        BigInteger by2 = ModP(by * by);
        BigInteger bx2 = ModP((by2 - 1) * BigInteger.ModPow(ModP(EdD * by2 + 1), EdP - 2, EdP));
        BigInteger bx = BigInteger.ModPow(bx2, (EdP + 3) / 8, EdP);
        if (ModP(bx * bx - bx2) != 0)
        {
            bx = ModP(bx * BigInteger.ModPow(2, (EdP - 1) / 4, EdP));
        }
        if (!bx.IsEven) bx = EdP - bx;
        return new BigInteger[] { bx, by, BigInteger.One, ModP(bx * by) };
    }

    private static BigInteger[] EdAdd(BigInteger[] p, BigInteger[] q)
    {
        BigInteger a = ModP((p[1] - p[0]) * (q[1] - q[0]));
        BigInteger b = ModP((p[1] + p[0]) * (q[1] + q[0]));
        BigInteger c = ModP(ModP(p[3] * EdD2) * q[3]);
        BigInteger d = ModP(ModP(p[2] * 2) * q[2]);
        BigInteger e = ModP(b - a);
        BigInteger f = ModP(d - c);
        BigInteger g = ModP(d + c);
        BigInteger h = ModP(b + a);
        return new BigInteger[] { ModP(e * f), ModP(g * h), ModP(f * g), ModP(e * h) };
    }

    private static BigInteger[] EdMul(BigInteger[] pt, BigInteger s)
    {
        BigInteger[] acc = new BigInteger[] { BigInteger.Zero, BigInteger.One, BigInteger.One, BigInteger.Zero };
        BigInteger[] cur = pt;
        while (s > 0)
        {
            if (!s.IsEven) acc = EdAdd(acc, cur);
            cur = EdAdd(cur, cur);
            s >>= 1;
        }
        return acc;
    }

    private static byte[] EdEncode(BigInteger[] pt)
    {
        BigInteger zi = BigInteger.ModPow(pt[2], EdP - 2, EdP);
        BigInteger x = ModP(pt[0] * zi);
        BigInteger y = ModP(pt[1] * zi);
        byte[] b = ToLe32(y);
        if (!x.IsEven) b[31] |= 0x80;
        return b;
    }

    private static byte[] ComputeSha256(byte[] data)
    {
        using (var sha = SHA256.Create()) return sha.ComputeHash(data);
    }

    private static byte[] ComputeSha512(byte[] a, byte[] b, byte[] c)
    {
        using (var sha = SHA512.Create())
        {
            int len = a.Length + (b != null ? b.Length : 0) + (c != null ? c.Length : 0);
            byte[] buf = new byte[len];
            int off = 0;
            Buffer.BlockCopy(a, 0, buf, off, a.Length); off += a.Length;
            if (b != null) { Buffer.BlockCopy(b, 0, buf, off, b.Length); off += b.Length; }
            if (c != null) { Buffer.BlockCopy(c, 0, buf, off, c.Length); }
            return sha.ComputeHash(buf);
        }
    }

    private static byte[] Ed25519SignSection(byte[] seed, byte[] msg)
    {
        byte[] h = ComputeSha512(seed, null, null);
        byte[] aBytes = new byte[32];
        Buffer.BlockCopy(h, 0, aBytes, 0, 32);
        aBytes[0] &= 248;
        aBytes[31] &= 127;
        aBytes[31] |= 64;
        BigInteger aInt = FromLeUnsigned(aBytes);

        byte[] prefix = new byte[32];
        Buffer.BlockCopy(h, 32, prefix, 0, 32);

        byte[] pub = EdEncode(EdMul(EdBase, aInt));
        BigInteger r = ModL(FromLeUnsigned(ComputeSha512(prefix, msg, null)));
        byte[] rEnc = EdEncode(EdMul(EdBase, r));
        BigInteger k = ModL(FromLeUnsigned(ComputeSha512(rEnc, pub, msg)));
        BigInteger s = ModL(r + k * aInt);

        byte[] sec = new byte[96];
        Buffer.BlockCopy(pub, 0, sec, 0, 32);
        Buffer.BlockCopy(rEnc, 0, sec, 32, 32);
        Buffer.BlockCopy(ToLe32(s), 0, sec, 64, 32);
        return sec;
    }

    private static byte[] ComputeSigningDigest(List<Tuple<ushort, byte[]>> sections)
    {
        using (var ms = new MemoryStream())
        {
            ms.Write(SigningDomain, 0, SigningDomain.Length);
            byte[] hdr = new byte[10];
            foreach (var sec in sections)
            {
                if (sec.Item1 == SectionSignature) continue;
                WriteU16(hdr, 0, sec.Item1);
                WriteU64(hdr, 2, (ulong)sec.Item2.Length);
                ms.Write(hdr, 0, 10);
                ms.Write(sec.Item2, 0, sec.Item2.Length);
            }
            return ComputeSha256(ms.ToArray());
        }
    }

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

    public static byte[] BuildLocalesBundle(string localesDir)
    {
        if (string.IsNullOrEmpty(localesDir)) return null;
        if (File.Exists(localesDir)) return File.ReadAllBytes(localesDir);
        if (!Directory.Exists(localesDir)) return null;

        string[] files = Directory.GetFiles(localesDir, "*.artloc");
        if (files.Length == 0) return null;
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
                        if (!string.IsNullOrEmpty(parsed)) locCode = parsed;
                        break;
                    }
                    if (t.StartsWith("[", StringComparison.Ordinal)) break;
                }
            }
            sb.Append("@@locale=").Append(locCode).Append('\n');
            sb.Append(text.Replace("\r\n", "\n"));
            if (!text.EndsWith("\n", StringComparison.Ordinal)) sb.Append('\n');
        }
        return new UTF8Encoding(false).GetBytes(sb.ToString());
    }

    public static int Pack(string manifestPath, string elfPath, string iconPath, string outPath)
    {
        return Pack(manifestPath, elfPath, iconPath, "", outPath);
    }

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
        byte[] digest = ComputeSigningDigest(sections);
        byte[] sigSection = Ed25519SignSection(DefaultSigningSeed, digest);
        sections.Add(Tuple.Create(SectionSignature, sigSection));
        headerFlags |= FlagSigned;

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
        WriteU32(buf, 28, headerFlags);           // flags (bit0=installer, bit1=signed)

        string parent = Path.GetDirectoryName(outPath);
        if (!string.IsNullOrEmpty(parent))
        {
            Directory.CreateDirectory(parent);
        }
        File.WriteAllBytes(outPath, buf);
        return totalSize;
    }
}
