// ============================================================================
// Artan OS Zero-Dependency .NET Signed OTA Update Packager (`.artupd`)
// (`scripts/dotnet/ArtUpdPacker.cs`)
//
// Byte-for-byte compatible C# 5 equivalent of `scripts/lib/artupd_packer.py`
// verified by `shared/src/artupd.rs` and `kernel/src/crypto/pkg_sign.rs`.
// Produces CRC-32 + per-file SHA-256 + RFC 8032 Ed25519 signed `*.artupd`
// binaries, signed `manifest.cfg` files, and `release.json` metadata.
// ============================================================================

using System;
using System.Collections.Generic;
using System.IO;
using System.Numerics;
using System.Security.Cryptography;
using System.Text;

public static class ArtUpdPacker
{
    public const uint ArtUpdVersion = 1;
    public const int HeaderSize = 160;
    public const int EntrySize = 128;

    public const uint FlagSigned = 1u << 0;
    public const uint FlagIncludesKernel = 1u << 1;
    public const uint FlagRebootRequired = 1u << 2;

    public const byte ActionWriteFile = 1;
    public const byte ActionDeleteFile = 2;
    public const byte ActionSignature = 7;

    public const byte VolRootVfs = 0;
    public const byte VolEfiEsp = 1;

    private static readonly byte[] Magic = new byte[] {
        (byte)'A', (byte)'R', (byte)'T', (byte)'U', (byte)'P', (byte)'D', 0, 1
    };
    private static readonly byte[] UpdDomainTag = Encoding.ASCII.GetBytes("ARTUPD-ED25519-V1\0");
    private static readonly byte[] ManifestDomainTag = Encoding.ASCII.GetBytes("ARTAN-UPDATE-ED25519-V1\0");
    private static readonly UTF8Encoding Utf8NoBom = new UTF8Encoding(false);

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
        using (SHA256 sha = SHA256.Create()) return sha.ComputeHash(data);
    }

    private static byte[] ComputeSha512(byte[] a, byte[] b, byte[] c)
    {
        using (SHA512 sha = SHA512.Create())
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

    private static byte[] DefaultSigningSeed()
    {
        return ComputeSha256(Encoding.ASCII.GetBytes("Artan OS 1.0 Official Ed25519 Signing Key"));
    }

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

    private static void Ed25519SignPair(byte[] seed, byte[] msg, out byte[] pub, out byte[] sig)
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

        pub = EdEncode(EdMul(EdBase, aInt));
        BigInteger r = ModL(FromLeUnsigned(ComputeSha512(prefix, msg, null)));
        byte[] rEnc = EdEncode(EdMul(EdBase, r));
        BigInteger k = ModL(FromLeUnsigned(ComputeSha512(rEnc, pub, msg)));
        BigInteger s = ModL(r + k * aInt);

        sig = new byte[64];
        Buffer.BlockCopy(rEnc, 0, sig, 0, 32);
        Buffer.BlockCopy(ToLe32(s), 0, sig, 32, 32);
    }

    private static string BytesToHex(byte[] bytes)
    {
        StringBuilder sb = new StringBuilder(bytes.Length * 2);
        for (int i = 0; i < bytes.Length; i++)
        {
            sb.Append(bytes[i].ToString("x2"));
        }
        return sb.ToString();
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
                uint mask = (crc & 1u) != 0 ? 0xFFFFFFFFu : 0u;
                crc = (crc >> 1) ^ (0xEDB88320u & mask);
            }
        }
        return ~crc;
    }

    private static int Align8(int n)
    {
        return (n + 7) & ~7;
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

    private static byte[] PadUtf8(string text, int width)
    {
        byte[] raw = Utf8NoBom.GetBytes(text ?? "");
        byte[] outBuf = new byte[width];
        Buffer.BlockCopy(raw, 0, outBuf, 0, Math.Min(width, raw.Length));
        return outBuf;
    }

    private static string CleanSingleLine(string text)
    {
        if (string.IsNullOrEmpty(text)) return "";
        string replaced = text.Replace('\r', ' ').Replace('\n', ' ');
        string[] parts = replaced.Split((char[])null, StringSplitOptions.RemoveEmptyEntries);
        return string.Join(" ", parts);
    }

    private static string EscapeJson(string s)
    {
        if (s == null) return "";
        StringBuilder sb = new StringBuilder(s.Length + 8);
        for (int i = 0; i < s.Length; i++)
        {
            char c = s[i];
            if (c == '"') sb.Append("\\\"");
            else if (c == '\\') sb.Append("\\\\");
            else if (c == '\b') sb.Append("\\b");
            else if (c == '\f') sb.Append("\\f");
            else if (c == '\n') sb.Append("\\n");
            else if (c == '\r') sb.Append("\\r");
            else if (c == '\t') sb.Append("\\t");
            else if (c < 0x20) sb.AppendFormat("\\u{0:x4}", (int)c);
            else sb.Append(c);
        }
        return sb.ToString();
    }

    // ========================================================================
    // Public Data Models
    // ========================================================================
    public sealed class UpdateEntrySpec
    {
        public byte Action;
        public byte TargetVol;
        public string DestPath;
        public byte[] Payload;
        public uint Flags;

        public static UpdateEntrySpec WriteFile(byte targetVol, string destPath, byte[] payload)
        {
            return new UpdateEntrySpec
            {
                Action = ActionWriteFile,
                TargetVol = targetVol,
                DestPath = destPath,
                Payload = payload ?? new byte[0],
                Flags = 0
            };
        }

        public static UpdateEntrySpec DeleteFile(string destPath)
        {
            return new UpdateEntrySpec
            {
                Action = ActionDeleteFile,
                TargetVol = VolRootVfs,
                DestPath = destPath,
                Payload = new byte[0],
                Flags = 0
            };
        }
    }

    public sealed class ReleaseBundleResult
    {
        public string PackagePath;
        public string ManifestPath;
        public string ReleaseJsonPath;
        public int PackageSize;
        public string PackageSha256;
        public bool IncludesKernel;
        public int EntryCount;
    }

    private sealed class PreparedEntry
    {
        public byte Action;
        public byte TargetVol;
        public uint Flags;
        public byte[] PathBytes;
        public byte[] FileSha;
        public byte[] Payload;
    }

    private static void ValidateEntrySpec(UpdateEntrySpec spec)
    {
        string p = (spec.DestPath ?? "").Trim();
        if (string.IsNullOrEmpty(p) || p.IndexOf("..", StringComparison.Ordinal) >= 0 ||
            p.IndexOf('\\') >= 0 || p.IndexOf('\0') >= 0)
        {
            throw new ArgumentException("Unsafe update destination path: " + spec.DestPath);
        }
        if (Utf8NoBom.GetByteCount(p) > 72)
        {
            throw new ArgumentException("Update destination path exceeds 72 bytes: " + p);
        }
        if (spec.TargetVol == VolRootVfs)
        {
            if (!(p.StartsWith("/System/", StringComparison.Ordinal) ||
                  p.StartsWith("/Boot/", StringComparison.Ordinal) ||
                  p.StartsWith("/Data/System/", StringComparison.Ordinal)))
            {
                throw new ArgumentException(
                    "ROOT_VFS update path must start with /System/, /Boot/, or /Data/System/: " + p);
            }
        }
        else if (spec.TargetVol == VolEfiEsp)
        {
            string rel = p.TrimStart('/');
            if (!(rel.StartsWith("Boot/", StringComparison.Ordinal) ||
                  rel.StartsWith("EFI/BOOT/", StringComparison.Ordinal)))
            {
                throw new ArgumentException(
                    "EFI_ESP update path must start with Boot/ or EFI/BOOT/: " + p);
            }
        }
        else
        {
            throw new ArgumentException("Unknown target volume: " + spec.TargetVol);
        }
    }

    public static List<UpdateEntrySpec> CollectFromBuild(string repoRoot, bool includeKernel)
    {
        List<UpdateEntrySpec> entries = new List<UpdateEntrySpec>();
        string buildDir = Path.Combine(repoRoot, "build");

        string appsDir = Path.Combine(buildDir, "apps");
        if (Directory.Exists(appsDir))
        {
            string[] files = Directory.GetFiles(appsDir, "*.artapp");
            Array.Sort(files, StringComparer.Ordinal);
            for (int i = 0; i < files.Length; i++)
            {
                entries.Add(UpdateEntrySpec.WriteFile(
                    VolRootVfs,
                    "/System/Apps/" + Path.GetFileName(files[i]),
                    File.ReadAllBytes(files[i])));
            }
        }

        string drvsDir = Path.Combine(buildDir, "drivers");
        if (Directory.Exists(drvsDir))
        {
            string[] files = Directory.GetFiles(drvsDir, "*.artdrv");
            Array.Sort(files, StringComparer.Ordinal);
            for (int i = 0; i < files.Length; i++)
            {
                entries.Add(UpdateEntrySpec.WriteFile(
                    VolRootVfs,
                    "/System/Drivers/" + Path.GetFileName(files[i]),
                    File.ReadAllBytes(files[i])));
            }
        }

        string langDir = Path.Combine(repoRoot, "assets", "Languages");
        if (Directory.Exists(langDir))
        {
            string[] files = Directory.GetFiles(langDir, "*.artloc");
            Array.Sort(files, StringComparer.Ordinal);
            for (int i = 0; i < files.Length; i++)
            {
                entries.Add(UpdateEntrySpec.WriteFile(
                    VolRootVfs,
                    "/System/Languages/" + Path.GetFileName(files[i]),
                    File.ReadAllBytes(files[i])));
            }
        }

        string rootsCa = Path.Combine(repoRoot, "assets", "Security", "roots.ca");
        if (File.Exists(rootsCa))
        {
            entries.Add(UpdateEntrySpec.WriteFile(
                VolRootVfs,
                "/System/Security/roots.ca",
                File.ReadAllBytes(rootsCa)));
        }

        if (includeKernel)
        {
            string[] profiles = new string[] { "release", "debug" };
            for (int i = 0; i < profiles.Length; i++)
            {
                string kElf = Path.Combine(repoRoot, "target", "x86_64-unknown-none", profiles[i], "artan-kernel");
                if (File.Exists(kElf))
                {
                    entries.Add(UpdateEntrySpec.WriteFile(VolEfiEsp, "Boot/kernel.elf", File.ReadAllBytes(kElf)));
                    break;
                }
            }
            for (int i = 0; i < profiles.Length; i++)
            {
                string efi = Path.Combine(repoRoot, "target", "x86_64-unknown-uefi", profiles[i], "artan-boot.efi");
                if (File.Exists(efi))
                {
                    entries.Add(UpdateEntrySpec.WriteFile(VolEfiEsp, "EFI/BOOT/BOOTX64.EFI", File.ReadAllBytes(efi)));
                    break;
                }
            }
        }

        return entries;
    }

    public static byte[] PackArtUpd(
        string targetVersion,
        string minVersion,
        string channel,
        string summary,
        IList<UpdateEntrySpec> entries,
        string outputPath,
        byte[] signingSeed,
        bool rebootRequired,
        out string shaHex)
    {
        if (string.IsNullOrWhiteSpace(targetVersion))
            throw new ArgumentException("targetVersion cannot be empty");
        if (entries == null || entries.Count == 0)
            throw new ArgumentException("At least one update entry is required");

        bool includesKernel = false;
        List<PreparedEntry> prepared = new List<PreparedEntry>();
        for (int i = 0; i < entries.Count; i++)
        {
            UpdateEntrySpec spec = entries[i];
            ValidateEntrySpec(spec);
            if (spec.TargetVol == VolEfiEsp) includesKernel = true;
            byte[] payload = spec.Action == ActionWriteFile ? (spec.Payload ?? new byte[0]) : new byte[0];
            byte[] fileSha = spec.Action == ActionWriteFile ? ComputeSha256(payload) : new byte[32];
            byte[] pathBytes = PadUtf8(spec.DestPath.Trim(), 72);
            prepared.Add(new PreparedEntry
            {
                Action = spec.Action,
                TargetVol = spec.TargetVol,
                Flags = spec.Flags,
                PathBytes = pathBytes,
                FileSha = fileSha,
                Payload = payload
            });
        }

        uint flags = 0;
        if (signingSeed != null) flags |= FlagSigned;
        if (includesKernel) flags |= FlagIncludesKernel;
        if (rebootRequired) flags |= FlagRebootRequired;

        string chClean = (channel ?? "").Trim().ToLowerInvariant();
        if (string.IsNullOrEmpty(chClean)) chClean = "stable";

        byte[] verB = PadUtf8(targetVersion.Trim(), 32);
        byte[] minB = PadUtf8((minVersion ?? "").Trim(), 32);
        byte[] chB = PadUtf8(chClean, 16);
        byte[] sumB = PadUtf8((summary ?? "").Trim(), 48);

        if (signingSeed != null)
        {
            byte[] digest;
            using (MemoryStream ms = new MemoryStream())
            {
                ms.Write(UpdDomainTag, 0, UpdDomainTag.Length);
                byte[] vf = new byte[8];
                WriteU32(vf, 0, ArtUpdVersion);
                WriteU32(vf, 4, flags);
                ms.Write(vf, 0, 8);
                ms.Write(verB, 0, verB.Length);
                ms.Write(minB, 0, minB.Length);
                ms.Write(chB, 0, chB.Length);
                ms.Write(sumB, 0, sumB.Length);

                byte[] ehdr = new byte[14];
                for (int i = 0; i < prepared.Count; i++)
                {
                    PreparedEntry pe = prepared[i];
                    ehdr[0] = pe.Action;
                    ehdr[1] = pe.TargetVol;
                    WriteU32(ehdr, 2, pe.Flags);
                    WriteU64(ehdr, 6, (ulong)pe.Payload.Length);
                    ms.Write(ehdr, 0, 14);
                    ms.Write(pe.PathBytes, 0, pe.PathBytes.Length);
                    ms.Write(pe.FileSha, 0, pe.FileSha.Length);
                    if (pe.Payload.Length > 0) ms.Write(pe.Payload, 0, pe.Payload.Length);
                }
                digest = ComputeSha256(ms.ToArray());
            }

            byte[] pub;
            byte[] sig;
            Ed25519SignPair(signingSeed, digest, out pub, out sig);
            byte[] sigPayload = new byte[96];
            Buffer.BlockCopy(pub, 0, sigPayload, 0, 32);
            Buffer.BlockCopy(sig, 0, sigPayload, 32, 64);

            prepared.Add(new PreparedEntry
            {
                Action = ActionSignature,
                TargetVol = VolRootVfs,
                Flags = 0,
                PathBytes = new byte[72],
                FileSha = new byte[32],
                Payload = sigPayload
            });
        }

        int entryCount = prepared.Count;
        int dirEnd = HeaderSize + entryCount * EntrySize;
        int cursor = Align8(dirEnd);

        int[] offsets = new int[entryCount];
        for (int i = 0; i < entryCount; i++)
        {
            if (prepared[i].Payload.Length > 0)
            {
                offsets[i] = cursor;
                cursor = Align8(cursor + prepared[i].Payload.Length);
            }
            else
            {
                offsets[i] = 0;
            }
        }

        int totalSize = cursor;
        byte[] buf = new byte[totalSize];

        for (int i = 0; i < entryCount; i++)
        {
            PreparedEntry pe = prepared[i];
            int ePos = HeaderSize + i * EntrySize;
            buf[ePos + 0] = pe.Action;
            buf[ePos + 1] = pe.TargetVol;
            WriteU16(buf, ePos + 2, 0);
            WriteU32(buf, ePos + 4, pe.Flags);
            WriteU64(buf, ePos + 8, (ulong)offsets[i]);
            WriteU64(buf, ePos + 16, (ulong)pe.Payload.Length);
            Buffer.BlockCopy(pe.FileSha, 0, buf, ePos + 24, 32);
            Buffer.BlockCopy(pe.PathBytes, 0, buf, ePos + 56, 72);
            if (pe.Payload.Length > 0)
            {
                Buffer.BlockCopy(pe.Payload, 0, buf, offsets[i], pe.Payload.Length);
            }
        }

        uint payloadCrc = Crc32(buf, HeaderSize, totalSize - HeaderSize);
        Buffer.BlockCopy(Magic, 0, buf, 0, 8);
        WriteU32(buf, 8, ArtUpdVersion);
        WriteU32(buf, 12, flags);
        WriteU32(buf, 16, (uint)entryCount);
        WriteU32(buf, 20, payloadCrc);
        WriteU64(buf, 24, (ulong)totalSize);
        Buffer.BlockCopy(verB, 0, buf, 32, 32);
        Buffer.BlockCopy(minB, 0, buf, 64, 32);
        Buffer.BlockCopy(chB, 0, buf, 96, 16);
        Buffer.BlockCopy(sumB, 0, buf, 112, 48);

        shaHex = BytesToHex(ComputeSha256(buf));
        string parent = Path.GetDirectoryName(outputPath);
        if (!string.IsNullOrEmpty(parent)) Directory.CreateDirectory(parent);
        File.WriteAllBytes(outputPath, buf);
        return buf;
    }

    public static void GenerateSignedManifest(
        string version,
        string minVersion,
        string channel,
        string packageUrl,
        int packageSize,
        string packageSha256,
        bool includesKernel,
        string summary,
        string notes,
        string releasedAt,
        byte[] signingSeed,
        out string manifestText,
        out string releaseJsonText)
    {
        string relDate = !string.IsNullOrEmpty(releasedAt)
            ? CleanSingleLine(releasedAt)
            : DateTime.UtcNow.ToString("yyyy-MM-dd");
        string verC = CleanSingleLine(version);
        string minC = CleanSingleLine(minVersion);
        string chC = CleanSingleLine(channel).ToLowerInvariant();
        if (string.IsNullOrEmpty(chC)) chC = "stable";
        string urlC = CleanSingleLine(packageUrl);
        string shaC = CleanSingleLine(packageSha256).ToLowerInvariant();
        string sumC = CleanSingleLine(summary);
        string notesC = CleanSingleLine(notes);

        string[] canonicalLines = new string[]
        {
            "version=" + verC,
            "min_version=" + minC,
            "channel=" + chC,
            "released_at=" + relDate,
            "package_url=" + urlC,
            "package_size=" + packageSize.ToString(),
            "package_sha256=" + shaC,
            "includes_kernel=" + (includesKernel ? "true" : "false"),
            "summary=" + sumC,
            "notes=" + notesC
        };
        string canonicalText = string.Join("\n", canonicalLines) + "\n";

        List<string> outLines = new List<string>();
        outLines.Add("# Artan OS Signed System Update Manifest");
        outLines.AddRange(canonicalLines);

        string pubHex = "";
        if (signingSeed != null)
        {
            byte[] canonBytes = Utf8NoBom.GetBytes(canonicalText);
            byte[] msg = new byte[ManifestDomainTag.Length + canonBytes.Length];
            Buffer.BlockCopy(ManifestDomainTag, 0, msg, 0, ManifestDomainTag.Length);
            Buffer.BlockCopy(canonBytes, 0, msg, ManifestDomainTag.Length, canonBytes.Length);
            byte[] digest = ComputeSha256(msg);
            byte[] pub;
            byte[] sig;
            Ed25519SignPair(signingSeed, digest, out pub, out sig);
            pubHex = BytesToHex(pub);
            string sigHex = BytesToHex(sig);
            outLines.Add("pubkey=" + pubHex);
            outLines.Add("sig=" + sigHex);
        }

        manifestText = string.Join("\n", outLines.ToArray()) + "\n";

        StringBuilder jb = new StringBuilder();
        jb.Append("{\n");
        jb.AppendFormat("  \"version\": \"{0}\",\n", EscapeJson(verC));
        jb.AppendFormat("  \"min_version\": \"{0}\",\n", EscapeJson(minC));
        jb.AppendFormat("  \"channel\": \"{0}\",\n", EscapeJson(chC));
        jb.AppendFormat("  \"released_at\": \"{0}\",\n", EscapeJson(relDate));
        jb.AppendFormat("  \"package_url\": \"{0}\",\n", EscapeJson(urlC));
        jb.AppendFormat("  \"package_size\": {0},\n", packageSize);
        jb.AppendFormat("  \"package_sha256\": \"{0}\",\n", EscapeJson(shaC));
        jb.AppendFormat("  \"includes_kernel\": {0},\n", includesKernel ? "true" : "false");
        jb.AppendFormat("  \"summary\": \"{0}\",\n", EscapeJson(sumC));
        jb.AppendFormat("  \"notes\": \"{0}\",\n", EscapeJson(notesC));
        jb.AppendFormat("  \"signed\": {0},\n", signingSeed != null ? "true" : "false");
        jb.AppendFormat("  \"pubkey\": \"{0}\"\n", EscapeJson(pubHex));
        jb.Append("}\n");
        releaseJsonText = jb.ToString();
    }

    public static ReleaseBundleResult WriteReleaseBundle(
        string outDir,
        string channel,
        string version,
        string minVersion,
        string summary,
        string notes,
        IList<UpdateEntrySpec> entries,
        string signingKeyHex,
        bool unsignedPkg,
        string packageUrlPrefix,
        string packageUrlOverride,
        bool flatUrlPrefix)
    {
        byte[] signingSeed = null;
        if (!unsignedPkg)
        {
            signingSeed = string.IsNullOrWhiteSpace(signingKeyHex)
                ? DefaultSigningSeed()
                : ParseHexSeed(signingKeyHex);
        }

        string ch = (channel ?? "").Trim().ToLowerInvariant();
        if (string.IsNullOrEmpty(ch)) ch = "stable";
        string chDir = Path.Combine(outDir, ch);
        Directory.CreateDirectory(chDir);

        string pkgName = "artan-os-" + version.Trim() + ".artupd";
        string pkgPath = Path.Combine(chDir, pkgName);

        string shaHex;
        byte[] rawBytes = PackArtUpd(
            version, minVersion, ch, summary, entries, pkgPath, signingSeed, true, out shaHex);

        bool includesKernel = false;
        for (int i = 0; i < entries.Count; i++)
        {
            if (entries[i].TargetVol == VolEfiEsp) { includesKernel = true; break; }
        }

        string pkgUrl;
        if (!string.IsNullOrWhiteSpace(packageUrlOverride))
        {
            pkgUrl = packageUrlOverride.Trim();
        }
        else if (!string.IsNullOrWhiteSpace(packageUrlPrefix))
        {
            string pfx = packageUrlPrefix.Trim().TrimEnd('/');
            pkgUrl = flatUrlPrefix ? (pfx + "/" + pkgName) : (pfx + "/" + ch + "/" + pkgName);
        }
        else
        {
            pkgUrl = "/v1/updates/packages/" + ch + "/" + pkgName;
        }

        string manifestText;
        string releaseJsonText;
        GenerateSignedManifest(
            version, minVersion, ch, pkgUrl, rawBytes.Length, shaHex,
            includesKernel, summary, notes, null, signingSeed,
            out manifestText, out releaseJsonText);

        string manifestPath = Path.Combine(chDir, "manifest.cfg");
        string releaseJsonPath = Path.Combine(chDir, "release.json");
        File.WriteAllText(manifestPath, manifestText, Utf8NoBom);
        File.WriteAllText(releaseJsonPath, releaseJsonText, Utf8NoBom);

        return new ReleaseBundleResult
        {
            PackagePath = pkgPath,
            ManifestPath = manifestPath,
            ReleaseJsonPath = releaseJsonPath,
            PackageSize = rawBytes.Length,
            PackageSha256 = shaHex,
            IncludesKernel = includesKernel,
            EntryCount = entries.Count
        };
    }
}
