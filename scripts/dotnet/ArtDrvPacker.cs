// ArtDrvPacker.cs — Zero-dependency Artan OS single-file `*.artdrv` v1 container packager.
// Produces byte-for-byte identical CRC32 + RFC 8032 Ed25519 binaries to `scripts/lib/artdrv_packer.py`.
using System;
using System.Collections.Generic;
using System.IO;
using System.Numerics;
using System.Security.Cryptography;
using System.Text;

public static class ArtDrvPacker
{
    public const ushort SECTION_MANIFEST  = 1;
    public const ushort SECTION_ELF64     = 2;
    public const ushort SECTION_FIRMWARE  = 3;
    public const ushort SECTION_CONFIG    = 4;
    public const ushort SECTION_SIGNATURE = 7;

    public const uint FLAG_SYSTEM      = 1u << 0;
    public const uint FLAG_SIGNED      = 1u << 1;
    public const uint FLAG_AUTOLOAD    = 1u << 2;
    public const uint FLAG_THIRD_PARTY = 1u << 3;

    private static readonly byte[] SigningDomain = Encoding.ASCII.GetBytes("ARTDRV-ED25519-V1\0");
    private static readonly BigInteger EdP = (BigInteger.One << 255) - 19;
    private static readonly BigInteger EdL = (BigInteger.One << 252) + BigInteger.Parse("27742317777372353535851937790883648493");
    private static readonly BigInteger EdD = Mod(-121665 * BigInteger.ModPow(121666, EdP - 2, EdP), EdP);
    private static readonly BigInteger EdD2 = Mod(2 * EdD, EdP);
    private static readonly BigInteger[] EdBase = ComputeBasePoint();

    private static BigInteger Mod(BigInteger v, BigInteger m) { var r = v % m; return r.Sign < 0 ? r + m : r; }

    private static BigInteger[] ComputeBasePoint()
    {
        BigInteger by = Mod(4 * BigInteger.ModPow(5, EdP - 2, EdP), EdP);
        BigInteger bx2 = Mod((by * by - 1) * BigInteger.ModPow(Mod(EdD * by * by + 1, EdP), EdP - 2, EdP), EdP);
        BigInteger bx = BigInteger.ModPow(bx2, (EdP + 3) / 8, EdP);
        if (Mod(bx * bx - bx2, EdP) != 0)
            bx = Mod(bx * BigInteger.ModPow(2, (EdP - 1) / 4, EdP), EdP);
        if (!bx.IsEven) bx = EdP - bx;
        return new BigInteger[] { bx, by, BigInteger.One, Mod(bx * by, EdP) };
    }

    private static BigInteger[] EdAdd(BigInteger[] p1, BigInteger[] p2)
    {
        BigInteger a = Mod((p1[1] - p1[0]) * (p2[1] - p2[0]), EdP);
        BigInteger b = Mod((p1[1] + p1[0]) * (p2[1] + p2[0]), EdP);
        BigInteger c = Mod(p1[3] * EdD2 * p2[3], EdP);
        BigInteger d = Mod(p1[2] * 2 * p2[2], EdP);
        BigInteger e = Mod(b - a, EdP);
        BigInteger f = Mod(d - c, EdP);
        BigInteger g = Mod(d + c, EdP);
        BigInteger h = Mod(b + a, EdP);
        return new BigInteger[] { Mod(e * f, EdP), Mod(g * h, EdP), Mod(f * g, EdP), Mod(e * h, EdP) };
    }

    private static BigInteger[] EdMul(BigInteger[] p, BigInteger s)
    {
        var acc = new BigInteger[] { BigInteger.Zero, BigInteger.One, BigInteger.One, BigInteger.Zero };
        var cur = p;
        while (s > 0)
        {
            if (!s.IsEven) acc = EdAdd(acc, cur);
            cur = EdAdd(cur, cur);
            s >>= 1;
        }
        return acc;
    }

    private static byte[] ToLittleEndian32(BigInteger v)
    {
        byte[] raw = v.ToByteArray();
        byte[] out32 = new byte[32];
        int copy = Math.Min(32, raw.Length);
        Array.Copy(raw, 0, out32, 0, copy);
        return out32;
    }

    private static BigInteger FromLittleEndianUnsigned(byte[] data, int off, int len)
    {
        byte[] tmp = new byte[len + 1];
        Array.Copy(data, off, tmp, 0, len);
        return new BigInteger(tmp);
    }

    private static byte[] EdEncode(BigInteger[] p)
    {
        BigInteger zInv = BigInteger.ModPow(p[2], EdP - 2, EdP);
        BigInteger x = Mod(p[0] * zInv, EdP);
        BigInteger y = Mod(p[1] * zInv, EdP);
        byte[] out32 = ToLittleEndian32(y);
        if (!x.IsEven) out32[31] |= 0x80;
        return out32;
    }

    private static byte[] DefaultSigningSeed()
    {
        using (var sha = SHA256.Create())
            return sha.ComputeHash(Encoding.ASCII.GetBytes("Artan OS 1.0 Official Ed25519 Signing Key"));
    }

    private static byte[] EdSignPayload(byte[] seed, byte[] digest)
    {
        using (var sha512 = SHA512.Create())
        {
            byte[] h = sha512.ComputeHash(seed);
            byte[] aBytes = new byte[32];
            Array.Copy(h, 0, aBytes, 0, 32);
            aBytes[0] &= 248; aBytes[31] &= 127; aBytes[31] |= 64;
            BigInteger aInt = FromLittleEndianUnsigned(aBytes, 0, 32);

            byte[] pub = EdEncode(EdMul(EdBase, aInt));

            byte[] rIn = new byte[32 + digest.Length];
            Array.Copy(h, 32, rIn, 0, 32);
            Array.Copy(digest, 0, rIn, 32, digest.Length);
            BigInteger r = Mod(FromLittleEndianUnsigned(sha512.ComputeHash(rIn), 0, 64), EdL);
            byte[] rEnc = EdEncode(EdMul(EdBase, r));

            byte[] kIn = new byte[64 + digest.Length];
            Array.Copy(rEnc, 0, kIn, 0, 32);
            Array.Copy(pub, 0, kIn, 32, 32);
            Array.Copy(digest, 0, kIn, 64, digest.Length);
            BigInteger k = Mod(FromLittleEndianUnsigned(sha512.ComputeHash(kIn), 0, 64), EdL);
            BigInteger s = Mod(r + k * aInt, EdL);

            byte[] out96 = new byte[96];
            Array.Copy(pub, 0, out96, 0, 32);
            Array.Copy(rEnc, 0, out96, 32, 32);
            Array.Copy(ToLittleEndian32(s), 0, out96, 64, 32);
            return out96;
        }
    }

    private static byte[] ComputeSigningDigest(List<Tuple<ushort, byte[]>> sections)
    {
        using (var ms = new MemoryStream())
        {
            ms.Write(SigningDomain, 0, SigningDomain.Length);
            foreach (var sec in sections)
            {
                if (sec.Item1 == SECTION_SIGNATURE) continue;
                byte[] k = BitConverter.GetBytes(sec.Item1);
                byte[] l = BitConverter.GetBytes((ulong)sec.Item2.Length);
                ms.Write(k, 0, 2);
                ms.Write(l, 0, 8);
                ms.Write(sec.Item2, 0, sec.Item2.Length);
            }
            using (var sha = SHA256.Create())
                return sha.ComputeHash(ms.ToArray());
        }
    }

    public static uint Crc32(byte[] data, int offset, int count)
    {
        uint crc = 0xFFFFFFFFu;
        for (int i = offset; i < offset + count; i++)
        {
            crc ^= data[i];
            for (int b = 0; b < 8; b++)
            {
                uint mask = (crc & 1u) != 0 ? 0xFFFFFFFFu : 0u;
                crc = (crc >> 1) ^ (0xEDB88320u & mask);
            }
        }
        return ~crc;
    }

    private static ulong Align8(ulong n) { return (n + 7UL) & ~7UL; }

    private static bool HasAutoload(byte[] manifestBytes)
    {
        string text = Encoding.UTF8.GetString(manifestBytes);
        foreach (var raw in text.Split('\n'))
        {
            string t = raw.Trim();
            if (t.StartsWith("autoload=", StringComparison.OrdinalIgnoreCase))
            {
                string v = t.Substring(9).Trim().ToLowerInvariant();
                return v == "true" || v == "1" || v == "on" || v == "yes";
            }
        }
        return false;
    }

    private static void WriteU16(byte[] buf, int off, ushort v) { buf[off] = (byte)(v & 0xFF); buf[off + 1] = (byte)(v >> 8); }
    private static void WriteU32(byte[] buf, int off, uint v) { for (int i = 0; i < 4; i++) buf[off + i] = (byte)((v >> (i * 8)) & 0xFF); }
    private static void WriteU64(byte[] buf, int off, ulong v) { for (int i = 0; i < 8; i++) buf[off + i] = (byte)((v >> (i * 8)) & 0xFF); }

    private static byte[] ParseHexSeed(string hex)
    {
        string clean = hex.Trim();
        if (clean.Length != 64)
            throw new ArgumentException("Ed25519 signing key seed must be exactly 64 hex characters (32 bytes).");
        byte[] outBytes = new byte[32];
        for (int i = 0; i < 32; i++)
            outBytes[i] = Convert.ToByte(clean.Substring(i * 2, 2), 16);
        return outBytes;
    }

    public static long Pack(string manifestPath, string elfPath, string firmwarePath, string configPath, bool isSystem, string outPath)
    {
        return Pack(manifestPath, elfPath, firmwarePath, configPath, isSystem, outPath, null, false);
    }

    public static long Pack(string manifestPath, string elfPath, string firmwarePath, string configPath, bool isSystem, string outPath, string signingKeyHex, bool unsignedPkg)
    {
        byte[] manifestData = File.ReadAllBytes(manifestPath);
        byte[] elfData = File.ReadAllBytes(elfPath);
        if (elfData.Length < 4 || elfData[0] != 0x7F || elfData[1] != (byte)'E' || elfData[2] != (byte)'L' || elfData[3] != (byte)'F')
            throw new InvalidDataException("Input driver ELF is not a valid ELF64 binary: " + elfPath);

        var sections = new List<Tuple<ushort, byte[]>>();
        sections.Add(Tuple.Create(SECTION_MANIFEST, manifestData));
        sections.Add(Tuple.Create(SECTION_ELF64, elfData));
        if (!string.IsNullOrEmpty(firmwarePath) && File.Exists(firmwarePath))
            sections.Add(Tuple.Create(SECTION_FIRMWARE, File.ReadAllBytes(firmwarePath)));
        if (!string.IsNullOrEmpty(configPath) && File.Exists(configPath))
            sections.Add(Tuple.Create(SECTION_CONFIG, File.ReadAllBytes(configPath)));

        uint flags = isSystem ? FLAG_SYSTEM : FLAG_THIRD_PARTY;
        if (HasAutoload(manifestData)) flags |= FLAG_AUTOLOAD;

        if (!unsignedPkg)
        {
            byte[] seed = string.IsNullOrWhiteSpace(signingKeyHex)
                ? DefaultSigningSeed()
                : ParseHexSeed(signingKeyHex);
            byte[] digest = ComputeSigningDigest(sections);
            byte[] sigPayload = EdSignPayload(seed, digest);
            sections.Add(Tuple.Create(SECTION_SIGNATURE, sigPayload));
            flags |= FLAG_SIGNED;
        }

        const int HeaderSize = 32;
        const int SectionSize = 32;
        ulong dirEnd = (ulong)(HeaderSize + sections.Count * SectionSize);
        ulong cursor = Align8(dirEnd);

        ulong[] offsets = new ulong[sections.Count];
        for (int i = 0; i < sections.Count; i++)
        {
            offsets[i] = cursor;
            cursor = Align8(cursor + (ulong)sections[i].Item2.Length);
        }

        byte[] buf = new byte[(int)cursor];
        for (int i = 0; i < sections.Count; i++)
        {
            int secOff = HeaderSize + i * SectionSize;
            byte[] payload = sections[i].Item2;
            uint secCrc = Crc32(payload, 0, payload.Length);
            WriteU16(buf, secOff + 0, sections[i].Item1);
            WriteU16(buf, secOff + 2, 0);
            WriteU32(buf, secOff + 4, 0);
            WriteU64(buf, secOff + 8, offsets[i]);
            WriteU64(buf, secOff + 16, (ulong)payload.Length);
            WriteU32(buf, secOff + 24, secCrc);
            WriteU32(buf, secOff + 28, 0);
            Array.Copy(payload, 0, buf, (int)offsets[i], payload.Length);
        }

        uint payloadCrc = Crc32(buf, HeaderSize, buf.Length - HeaderSize);
        byte[] magic = new byte[] { (byte)'A', (byte)'R', (byte)'T', (byte)'D', (byte)'R', (byte)'V', 0, 1 };
        Array.Copy(magic, 0, buf, 0, 8);
        WriteU16(buf, 8, 1);
        WriteU16(buf, 10, 1);
        WriteU32(buf, 12, (uint)sections.Count);
        WriteU64(buf, 16, cursor);
        WriteU32(buf, 24, payloadCrc);
        WriteU32(buf, 28, flags);

        string outDir = Path.GetDirectoryName(outPath);
        if (!string.IsNullOrEmpty(outDir)) Directory.CreateDirectory(outDir);
        File.WriteAllBytes(outPath, buf);
        return (long)cursor;
    }
}
