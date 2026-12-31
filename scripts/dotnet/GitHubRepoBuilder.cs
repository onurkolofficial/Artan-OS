// ============================================================================
// Artan OS Zero-Dependency .NET Static GitHub Pages Store & OTA Repo Builder
// (`scripts/dotnet/GitHubRepoBuilder.cs`)
//
// Pure C# 5 equivalent of `scripts/lib/github_repo.py`. Validates
// `store/developers.json`, `store/apps.json`, `.artapp` binary containers,
// and signed OTA manifests; syncs built `.artapp` binaries; and emits the
// complete static GitHub Pages API (`.kv` + `.json`) + Web Portal (`index.html`).
// ============================================================================

using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Security.Cryptography;
using System.Text;

public static class GitHubRepoBuilder
{
    private const int ArtAppHeaderSize = 32;
    private const int ArtAppSectionSize = 32;
    private const ushort SectionManifest = 1;
    private const ushort SectionElf64 = 2;
    private const ushort SectionIconPng = 3;
    private const ushort SectionSignature = 7;

    private const string OfficialPubKeyHex = "5b6cbcfc102d421709f8374f8468d2da42a397f4d47f61bf5ec0d0803b571ffb";
    private static readonly byte[] ArtAppMagic = new byte[] {
        (byte)'A', (byte)'R', (byte)'T', (byte)'A', (byte)'P', (byte)'P', 0, 1
    };
    private static readonly UTF8Encoding Utf8NoBom = new UTF8Encoding(false);

    private static readonly HashSet<string> ValidCategories = new HashSet<string>(StringComparer.Ordinal)
    {
        "Productivity", "Utilities", "Media", "System", "Developer", "Games", "Graphics", "Internet", "Apps"
    };

    // ========================================================================
    // Minimal Ordered JSON Object & Zero-Dependency Parser / Pretty Serializer
    // ========================================================================
    private sealed class JsonObj
    {
        public readonly List<string> Keys = new List<string>();
        public readonly Dictionary<string, object> Map = new Dictionary<string, object>(StringComparer.Ordinal);

        public object this[string key]
        {
            get
            {
                object val;
                return Map.TryGetValue(key, out val) ? val : null;
            }
            set
            {
                if (!Map.ContainsKey(key)) Keys.Add(key);
                Map[key] = value;
            }
        }

        public bool ContainsKey(string key) { return Map.ContainsKey(key); }

        public string GetStr(string key, string defVal)
        {
            object v;
            if (!Map.TryGetValue(key, out v) || v == null) return defVal;
            return Convert.ToString(v, CultureInfo.InvariantCulture);
        }

        public long GetLong(string key, long defVal)
        {
            object v;
            if (!Map.TryGetValue(key, out v) || v == null) return defVal;
            if (v is long) return (long)v;
            if (v is int) return (int)v;
            if (v is double) return (long)(double)v;
            long parsed;
            return long.TryParse(Convert.ToString(v, CultureInfo.InvariantCulture), out parsed) ? parsed : defVal;
        }

        public bool GetBool(string key, bool defVal)
        {
            object v;
            if (!Map.TryGetValue(key, out v) || v == null) return defVal;
            if (v is bool) return (bool)v;
            if (v is long) return (long)v != 0;
            string s = Convert.ToString(v, CultureInfo.InvariantCulture);
            return !string.IsNullOrEmpty(s) && !string.Equals(s, "false", StringComparison.OrdinalIgnoreCase) && s != "0";
        }

        public List<object> GetList(string key)
        {
            object v;
            return Map.TryGetValue(key, out v) ? (v as List<object>) : null;
        }
    }

    private sealed class JsonParser
    {
        private readonly string _s;
        private int _pos;

        public JsonParser(string s) { _s = s ?? ""; _pos = 0; }

        public object Parse()
        {
            SkipWs();
            object val = ParseValue();
            SkipWs();
            if (_pos != _s.Length) throw new FormatException("Unexpected trailing JSON content at position " + _pos);
            return val;
        }

        private void SkipWs()
        {
            while (_pos < _s.Length)
            {
                char c = _s[_pos];
                if (c == ' ' || c == '\t' || c == '\r' || c == '\n') _pos++;
                else break;
            }
        }

        private object ParseValue()
        {
            SkipWs();
            if (_pos >= _s.Length) throw new FormatException("Unexpected end of JSON");
            char c = _s[_pos];
            if (c == '{') return ParseObject();
            if (c == '[') return ParseArray();
            if (c == '"') return ParseString();
            if (c == 't') { Expect("true"); return true; }
            if (c == 'f') { Expect("false"); return false; }
            if (c == 'n') { Expect("null"); return null; }
            if (c == '-' || (c >= '0' && c <= '9')) return ParseNumber();
            throw new FormatException("Unexpected JSON token '" + c + "' at position " + _pos);
        }

        private void Expect(string lit)
        {
            if (_pos + lit.Length > _s.Length || _s.Substring(_pos, lit.Length) != lit)
                throw new FormatException("Expected '" + lit + "' at position " + _pos);
            _pos += lit.Length;
        }

        private JsonObj ParseObject()
        {
            _pos++; // '{'
            JsonObj obj = new JsonObj();
            SkipWs();
            if (_pos < _s.Length && _s[_pos] == '}') { _pos++; return obj; }
            while (true)
            {
                SkipWs();
                if (_pos >= _s.Length || _s[_pos] != '"')
                    throw new FormatException("Expected JSON object key at position " + _pos);
                string key = ParseString();
                SkipWs();
                if (_pos >= _s.Length || _s[_pos] != ':')
                    throw new FormatException("Expected ':' after key '" + key + "'");
                _pos++;
                obj[key] = ParseValue();
                SkipWs();
                if (_pos < _s.Length && _s[_pos] == ',') { _pos++; continue; }
                if (_pos < _s.Length && _s[_pos] == '}') { _pos++; break; }
                throw new FormatException("Expected ',' or '}' in JSON object at position " + _pos);
            }
            return obj;
        }

        private List<object> ParseArray()
        {
            _pos++; // '['
            List<object> list = new List<object>();
            SkipWs();
            if (_pos < _s.Length && _s[_pos] == ']') { _pos++; return list; }
            while (true)
            {
                list.Add(ParseValue());
                SkipWs();
                if (_pos < _s.Length && _s[_pos] == ',') { _pos++; continue; }
                if (_pos < _s.Length && _s[_pos] == ']') { _pos++; break; }
                throw new FormatException("Expected ',' or ']' in JSON array at position " + _pos);
            }
            return list;
        }

        private string ParseString()
        {
            _pos++; // '"'
            StringBuilder sb = new StringBuilder();
            while (_pos < _s.Length)
            {
                char c = _s[_pos++];
                if (c == '"') return sb.ToString();
                if (c == '\\')
                {
                    if (_pos >= _s.Length) throw new FormatException("Unterminated JSON escape");
                    char e = _s[_pos++];
                    if (e == '"') sb.Append('"');
                    else if (e == '\\') sb.Append('\\');
                    else if (e == '/') sb.Append('/');
                    else if (e == 'b') sb.Append('\b');
                    else if (e == 'f') sb.Append('\f');
                    else if (e == 'n') sb.Append('\n');
                    else if (e == 'r') sb.Append('\r');
                    else if (e == 't') sb.Append('\t');
                    else if (e == 'u')
                    {
                        if (_pos + 4 > _s.Length) throw new FormatException("Incomplete \\u escape");
                        int code = Convert.ToInt32(_s.Substring(_pos, 4), 16);
                        _pos += 4;
                        sb.Append((char)code);
                    }
                    else throw new FormatException("Invalid JSON escape '\\" + e + "'");
                }
                else
                {
                    sb.Append(c);
                }
            }
            throw new FormatException("Unterminated JSON string");
        }

        private object ParseNumber()
        {
            int start = _pos;
            if (_s[_pos] == '-') _pos++;
            while (_pos < _s.Length && _s[_pos] >= '0' && _s[_pos] <= '9') _pos++;
            bool isFloat = false;
            if (_pos < _s.Length && _s[_pos] == '.')
            {
                isFloat = true;
                _pos++;
                while (_pos < _s.Length && _s[_pos] >= '0' && _s[_pos] <= '9') _pos++;
            }
            if (_pos < _s.Length && (_s[_pos] == 'e' || _s[_pos] == 'E'))
            {
                isFloat = true;
                _pos++;
                if (_pos < _s.Length && (_s[_pos] == '+' || _s[_pos] == '-')) _pos++;
                while (_pos < _s.Length && _s[_pos] >= '0' && _s[_pos] <= '9') _pos++;
            }
            string num = _s.Substring(start, _pos - start);
            if (isFloat) return double.Parse(num, CultureInfo.InvariantCulture);
            return long.Parse(num, CultureInfo.InvariantCulture);
        }
    }

    private static string SerializeJson(object val)
    {
        StringBuilder sb = new StringBuilder();
        WriteJsonValue(sb, val, 0);
        sb.Append('\n');
        return sb.ToString();
    }

    private static void WriteIndent(StringBuilder sb, int depth)
    {
        for (int i = 0; i < depth * 2; i++) sb.Append(' ');
    }

    private static void WriteJsonString(StringBuilder sb, string s)
    {
        sb.Append('"');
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
        sb.Append('"');
    }

    private static void WriteJsonValue(StringBuilder sb, object val, int depth)
    {
        if (val == null) { sb.Append("null"); return; }
        if (val is bool) { sb.Append(((bool)val) ? "true" : "false"); return; }
        if (val is long || val is int || val is uint || val is ulong)
        {
            sb.Append(Convert.ToString(val, CultureInfo.InvariantCulture));
            return;
        }
        if (val is double)
        {
            sb.Append(((double)val).ToString("R", CultureInfo.InvariantCulture));
            return;
        }
        string str = val as string;
        if (str != null) { WriteJsonString(sb, str); return; }

        List<object> arr = val as List<object>;
        if (arr != null)
        {
            if (arr.Count == 0) { sb.Append("[]"); return; }
            sb.Append("[\n");
            for (int i = 0; i < arr.Count; i++)
            {
                WriteIndent(sb, depth + 1);
                WriteJsonValue(sb, arr[i], depth + 1);
                if (i + 1 < arr.Count) sb.Append(',');
                sb.Append('\n');
            }
            WriteIndent(sb, depth);
            sb.Append(']');
            return;
        }

        JsonObj obj = val as JsonObj;
        if (obj != null)
        {
            if (obj.Keys.Count == 0) { sb.Append("{}"); return; }
            sb.Append("{\n");
            for (int i = 0; i < obj.Keys.Count; i++)
            {
                string k = obj.Keys[i];
                WriteIndent(sb, depth + 1);
                WriteJsonString(sb, k);
                sb.Append(": ");
                WriteJsonValue(sb, obj.Map[k], depth + 1);
                if (i + 1 < obj.Keys.Count) sb.Append(',');
                sb.Append('\n');
            }
            WriteIndent(sb, depth);
            sb.Append('}');
            return;
        }

        WriteJsonString(sb, Convert.ToString(val, CultureInfo.InvariantCulture));
    }

    // ========================================================================
    // Helpers & Binary Validators
    // ========================================================================
    private static string UtcDate() { return DateTime.UtcNow.ToString("yyyy-MM-dd"); }

    private static string CollapseWs(string text)
    {
        if (string.IsNullOrEmpty(text)) return "";
        string[] parts = text.Split((char[])null, StringSplitOptions.RemoveEmptyEntries);
        return string.Join(" ", parts);
    }

    private static string SanitizePipe(string text)
    {
        if (string.IsNullOrEmpty(text)) return "";
        return CollapseWs(text.Replace('|', '/').Replace('\r', ' ').Replace('\n', ' '));
    }

    private static string SanitizeLine(string text)
    {
        if (string.IsNullOrEmpty(text)) return "";
        return CollapseWs(text.Replace('\r', ' ').Replace('\n', ' '));
    }

    private static bool IsValidHandle(string handle)
    {
        string h = (handle ?? "").Trim();
        if (h.Length < 3 || h.Length > 24) return false;
        for (int i = 0; i < h.Length; i++)
        {
            char c = h[i];
            bool ok = (c >= 'a' && c <= 'z') || (c >= '0' && c <= '9') || c == '_' || c == '-';
            if (!ok) return false;
        }
        return true;
    }

    private static bool IsValidAppId(string appId)
    {
        string a = (appId ?? "").Trim();
        if (a.Length < 3 || a.Length > 64 || a.IndexOf("..", StringComparison.Ordinal) >= 0 ||
            a.IndexOf('/') >= 0 || a.IndexOf('\\') >= 0) return false;
        for (int i = 0; i < a.Length; i++)
        {
            char c = a[i];
            bool ok = (c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z') ||
                      (c >= '0' && c <= '9') || c == '.' || c == '_' || c == '-';
            if (!ok) return false;
        }
        return true;
    }

    private static bool IsValidVersion(string ver)
    {
        string v = (ver ?? "").Trim();
        if (v.Length == 0 || v.Length > 32 || v.IndexOf("..", StringComparison.Ordinal) >= 0 ||
            v.IndexOf('/') >= 0 || v.IndexOf('\\') >= 0) return false;
        for (int i = 0; i < v.Length; i++)
        {
            char c = v[i];
            bool ok = (c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z') ||
                      (c >= '0' && c <= '9') || c == '.' || c == '_' || c == '-' || c == '+';
            if (!ok) return false;
        }
        return true;
    }

    private static bool IsHex64(string s)
    {
        if (string.IsNullOrEmpty(s) || s.Length != 64) return false;
        for (int i = 0; i < 64; i++)
        {
            char c = s[i];
            bool ok = (c >= '0' && c <= '9') || (c >= 'a' && c <= 'f');
            if (!ok) return false;
        }
        return true;
    }

    private static ushort ReadU16(byte[] b, int off) { return (ushort)(b[off] | (b[off + 1] << 8)); }
    private static uint ReadU32(byte[] b, int off) { return (uint)(b[off] | (b[off + 1] << 8) | (b[off + 2] << 16) | (b[off + 3] << 24)); }
    private static ulong ReadU64(byte[] b, int off) { return (ulong)ReadU32(b, off) | ((ulong)ReadU32(b, off + 4) << 32); }

    private static uint Crc32(byte[] data, int offset, int count)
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

    private static string BytesToHex(byte[] data, int offset, int count)
    {
        StringBuilder sb = new StringBuilder(count * 2);
        for (int i = offset; i < offset + count; i++) sb.Append(data[i].ToString("x2"));
        return sb.ToString();
    }

    private sealed class ArtAppMeta
    {
        public string AppId;
        public string Name;
        public string Version;
        public string Category;
        public string Summary;
        public string Description;
        public string MinOsVersion;
        public string Permissions;
        public int PackageSize;
        public string PackageSha256;
        public string SignatureStatus;
        public byte[] IconPng;
    }

    private static ArtAppMeta InspectArtAppBytes(byte[] raw)
    {
        if (raw.Length < ArtAppHeaderSize)
            throw new InvalidDataException("File is shorter than 32-byte .artapp header");
        for (int i = 0; i < 8; i++)
        {
            if (raw[i] != ArtAppMagic[i])
                throw new InvalidDataException("Invalid .artapp magic header (expected ARTAPP\\0\\x01)");
        }

        ushort version = ReadU16(raw, 8);
        uint sectionCount = ReadU32(raw, 12);
        ulong totalSize = ReadU64(raw, 16);
        uint payloadCrc32 = ReadU32(raw, 24);

        if (version != 1)
            throw new InvalidDataException("Unsupported .artapp container version: " + version);
        if (totalSize != (ulong)raw.Length)
            throw new InvalidDataException(string.Format(".artapp size mismatch (header={0}, actual={1})", totalSize, raw.Length));
        if (sectionCount == 0 || sectionCount > 64)
            throw new InvalidDataException("Invalid .artapp section count: " + sectionCount);

        int dirEnd = ArtAppHeaderSize + (int)sectionCount * ArtAppSectionSize;
        if (dirEnd > raw.Length)
            throw new InvalidDataException(".artapp section directory truncated");

        if (Crc32(raw, ArtAppHeaderSize, raw.Length - ArtAppHeaderSize) != payloadCrc32)
            throw new InvalidDataException(".artapp payload CRC32 integrity mismatch");

        byte[] manifestRaw = null;
        byte[] iconPng = null;
        byte[] sigBytes = null;
        bool hasElf = false;

        for (int idx = 0; idx < (int)sectionCount; idx++)
        {
            int offPos = ArtAppHeaderSize + idx * ArtAppSectionSize;
            ushort kind = ReadU16(raw, offPos + 0);
            ulong offset = ReadU64(raw, offPos + 8);
            ulong length = ReadU64(raw, offPos + 16);
            uint secCrc = ReadU32(raw, offPos + 24);

            if (offset < (ulong)dirEnd || offset + length > (ulong)raw.Length)
                throw new InvalidDataException(string.Format(".artapp section #{0} bounds out of range", idx));
            if (Crc32(raw, (int)offset, (int)length) != secCrc)
                throw new InvalidDataException(string.Format(".artapp section #{0} CRC32 mismatch", idx));

            if (kind == SectionManifest)
            {
                manifestRaw = new byte[(int)length];
                Buffer.BlockCopy(raw, (int)offset, manifestRaw, 0, (int)length);
            }
            else if (kind == SectionElf64)
            {
                hasElf = true;
            }
            else if (kind == SectionIconPng)
            {
                iconPng = new byte[(int)length];
                Buffer.BlockCopy(raw, (int)offset, iconPng, 0, (int)length);
            }
            else if (kind == SectionSignature)
            {
                sigBytes = new byte[(int)length];
                Buffer.BlockCopy(raw, (int)offset, sigBytes, 0, (int)length);
            }
        }

        if (manifestRaw == null || manifestRaw.Length == 0)
            throw new InvalidDataException(".artapp missing required MANIFEST section");
        if (!hasElf)
            throw new InvalidDataException(".artapp missing required ELF64 executable section");

        Dictionary<string, string> manifest = new Dictionary<string, string>(StringComparer.Ordinal);
        string mText = Encoding.UTF8.GetString(manifestRaw);
        using (StringReader sr = new StringReader(mText))
        {
            string line;
            while ((line = sr.ReadLine()) != null)
            {
                string t = line.Trim();
                if (t.Length == 0 || t.StartsWith("#", StringComparison.Ordinal)) continue;
                int eq = t.IndexOf('=');
                if (eq > 0)
                {
                    manifest[t.Substring(0, eq).Trim()] = t.Substring(eq + 1).Trim();
                }
            }
        }

        string appId = manifest.ContainsKey("id") ? manifest["id"].Trim() : "";
        if (!IsValidAppId(appId))
            throw new InvalidDataException("Invalid manifest app id: '" + appId + "'");

        string appVer = manifest.ContainsKey("version") ? manifest["version"].Trim() : "1.0.0";
        if (!IsValidVersion(appVer))
            throw new InvalidDataException("Invalid manifest version: '" + appVer + "'");

        string category = manifest.ContainsKey("category") ? manifest["category"].Trim() : "Utilities";
        if (!ValidCategories.Contains(category)) category = "Utilities";

        string sigStatus;
        if (sigBytes != null && sigBytes.Length == 96)
        {
            string pubHex = BytesToHex(sigBytes, 0, 32);
            sigStatus = string.Equals(pubHex, OfficialPubKeyHex, StringComparison.Ordinal)
                ? "Trusted (Official)"
                : "Signed (Developer)";
        }
        else if (sigBytes != null && sigBytes.Length > 0)
        {
            sigStatus = "Invalid Signature";
        }
        else
        {
            sigStatus = "Unsigned";
        }

        string name = (manifest.ContainsKey("name") && manifest["name"].Trim().Length > 0) ? manifest["name"].Trim() : appId;
        string summary = manifest.ContainsKey("description") ? manifest["description"].Trim() : "";
        string helpDetails = manifest.ContainsKey("help_details") ? manifest["help_details"].Trim() : "";
        string minOs = manifest.ContainsKey("min_os_version") ? manifest["min_os_version"].Trim() : "1.0.0.2701";
        string perms = manifest.ContainsKey("permissions") ? manifest["permissions"].Trim() : "";

        string shaHex;
        using (SHA256 sha = SHA256.Create())
        {
            byte[] h = sha.ComputeHash(raw);
            shaHex = BytesToHex(h, 0, h.Length);
        }

        return new ArtAppMeta
        {
            AppId = appId,
            Name = name,
            Version = appVer,
            Category = category,
            Summary = summary,
            Description = helpDetails.Length > 0 ? helpDetails : summary,
            MinOsVersion = minOs,
            Permissions = perms,
            PackageSize = raw.Length,
            PackageSha256 = shaHex,
            SignatureStatus = sigStatus,
            IconPng = iconPng
        };
    }

    private static void LoadRegistry(string storeDir, out List<JsonObj> devs, out List<JsonObj> apps)
    {
        string devPath = Path.Combine(storeDir, "developers.json");
        string appPath = Path.Combine(storeDir, "apps.json");
        if (!File.Exists(devPath)) throw new FileNotFoundException("Missing developer registry: " + devPath);
        if (!File.Exists(appPath)) throw new FileNotFoundException("Missing app registry: " + appPath);

        JsonObj devDoc = new JsonParser(File.ReadAllText(devPath, Encoding.UTF8)).Parse() as JsonObj;
        JsonObj appDoc = new JsonParser(File.ReadAllText(appPath, Encoding.UTF8)).Parse() as JsonObj;

        List<object> rawDevs = devDoc != null ? devDoc.GetList("developers") : null;
        List<object> rawApps = appDoc != null ? appDoc.GetList("apps") : null;
        if (rawDevs == null) throw new InvalidDataException("store/developers.json must contain a 'developers' array");
        if (rawApps == null) throw new InvalidDataException("store/apps.json must contain an 'apps' array");

        devs = new List<JsonObj>();
        for (int i = 0; i < rawDevs.Count; i++)
        {
            JsonObj d = rawDevs[i] as JsonObj;
            if (d == null) throw new InvalidDataException("developers[" + i + "] must be an object");
            devs.Add(d);
        }

        apps = new List<JsonObj>();
        for (int i = 0; i < rawApps.Count; i++)
        {
            JsonObj a = rawApps[i] as JsonObj;
            if (a == null) throw new InvalidDataException("apps[" + i + "] must be an object");
            apps.Add(a);
        }
    }

    private static Dictionary<string, JsonObj> ValidateRegistryInternal(string storeDir, List<JsonObj> devs, List<JsonObj> apps)
    {
        Dictionary<string, JsonObj> devMap = new Dictionary<string, JsonObj>(StringComparer.Ordinal);
        for (int i = 0; i < devs.Count; i++)
        {
            JsonObj d = devs[i];
            string handle = d.GetStr("handle", "").Trim();
            if (!IsValidHandle(handle))
                throw new InvalidDataException("developers[" + i + "] has invalid handle: '" + handle + "'");
            if (devMap.ContainsKey(handle))
                throw new InvalidDataException("Duplicate developer handle: '" + handle + "'");
            string name = d.GetStr("display_name", "").Trim();
            if (string.IsNullOrEmpty(name))
                throw new InvalidDataException("Developer '" + handle + "' missing display_name");
            devMap[handle] = d;
        }

        HashSet<string> seenApps = new HashSet<string>(StringComparer.Ordinal);
        for (int i = 0; i < apps.Count; i++)
        {
            JsonObj a = apps[i];
            string appId = a.GetStr("app_id", "").Trim();
            if (!IsValidAppId(appId))
                throw new InvalidDataException("apps[" + i + "] has invalid app_id: '" + appId + "'");
            if (seenApps.Contains(appId))
                throw new InvalidDataException("Duplicate app_id: '" + appId + "'");
            seenApps.Add(appId);

            string ver = a.GetStr("version", "").Trim();
            if (!IsValidVersion(ver))
                throw new InvalidDataException("App '" + appId + "' has invalid version: '" + ver + "'");

            string devH = a.GetStr("developer_handle", "").Trim();
            if (!devMap.ContainsKey(devH))
                throw new InvalidDataException("App '" + appId + "' references unknown developer_handle '" + devH + "'");

            string pkgUrl = a.GetStr("package_url", "").Trim();
            if (!(pkgUrl.StartsWith("https://", StringComparison.Ordinal) || pkgUrl.StartsWith("http://", StringComparison.Ordinal)))
                throw new InvalidDataException("App '" + appId + "' package_url must start with https:// or http:// (got '" + pkgUrl + "')");

            string sha = a.GetStr("package_sha256", "").Trim().ToLowerInvariant();
            if (!IsHex64(sha))
                throw new InvalidDataException("App '" + appId + "' has invalid 64-hex package_sha256: '" + sha + "'");

            long pkgSize = a.GetLong("package_size", 0);
            if (pkgSize <= 0)
                throw new InvalidDataException("App '" + appId + "' package_size must be > 0");
        }

        string updatesDir = Path.Combine(storeDir, "updates");
        string[] channels = new string[] { "stable", "beta" };
        for (int i = 0; i < channels.Length; i++)
        {
            string mpath = Path.Combine(updatesDir, channels[i], "manifest.cfg");
            if (File.Exists(mpath))
            {
                Dictionary<string, string> kv = new Dictionary<string, string>(StringComparer.Ordinal);
                string[] lines = File.ReadAllLines(mpath, Encoding.UTF8);
                for (int j = 0; j < lines.Length; j++)
                {
                    string t = lines[j].Trim();
                    if (t.Length == 0 || t.StartsWith("#", StringComparison.Ordinal)) continue;
                    int eq = t.IndexOf('=');
                    if (eq > 0) kv[t.Substring(0, eq).Trim()] = t.Substring(eq + 1).Trim();
                }
                string[] reqs = new string[] { "version", "package_url", "package_sha256" };
                for (int r = 0; r < reqs.Length; r++)
                {
                    if (!kv.ContainsKey(reqs[r]) || string.IsNullOrEmpty(kv[reqs[r]]))
                        throw new InvalidDataException(mpath + " missing required field '" + reqs[r] + "'");
                }
                if (kv["package_sha256"].Length != 64)
                    throw new InvalidDataException(mpath + " has invalid 64-hex package_sha256");
            }
        }

        return devMap;
    }

    public static string ValidateRegistry(string storeDir)
    {
        List<JsonObj> devs;
        List<JsonObj> apps;
        LoadRegistry(storeDir, out devs, out apps);
        ValidateRegistryInternal(storeDir, devs, apps);
        return string.Format("[GH-STORE] Validation OK ({0} developer(s), {1} app(s)).", devs.Count, apps.Count);
    }

    public static int SyncAppsFromDir(string storeDir, string appsDir, string releaseTag, string repo, string developerHandle)
    {
        if (!Directory.Exists(appsDir))
            throw new DirectoryNotFoundException("Apps directory not found: " + appsDir);
        if (string.IsNullOrWhiteSpace(releaseTag))
            throw new ArgumentException("--release-tag / -ReleaseTag is required when syncing apps.");

        List<JsonObj> devs;
        List<JsonObj> existingApps;
        LoadRegistry(storeDir, out devs, out existingApps);
        Dictionary<string, JsonObj> devMap = ValidateRegistryInternal(storeDir, devs, existingApps);
        if (!devMap.ContainsKey(developerHandle))
            throw new InvalidDataException("Developer handle '" + developerHandle + "' not found in developers.json");

        Dictionary<string, JsonObj> byId = new Dictionary<string, JsonObj>(StringComparer.Ordinal);
        for (int i = 0; i < existingApps.Count; i++)
        {
            string id = existingApps[i].GetStr("app_id", "");
            if (id.Length > 0) byId[id] = existingApps[i];
        }

        string iconsDir = Path.Combine(storeDir, "icons");
        Directory.CreateDirectory(iconsDir);
        string today = UtcDate();
        string repoClean = (repo ?? "").Trim().Trim('/');
        string tagClean = releaseTag.Trim();

        string[] files = Directory.GetFiles(appsDir, "*.artapp");
        Array.Sort(files, StringComparer.Ordinal);
        int synced = 0;

        for (int i = 0; i < files.Length; i++)
        {
            string fileName = Path.GetFileName(files[i]);
            if (fileName.EndsWith("-setup.artapp", StringComparison.Ordinal)) continue;

            ArtAppMeta meta = InspectArtAppBytes(File.ReadAllBytes(files[i]));
            string appId = meta.AppId;

            string iconOut = Path.Combine(iconsDir, appId + ".png");
            bool hasIcon = false;
            if (meta.IconPng != null && meta.IconPng.Length > 0)
            {
                File.WriteAllBytes(iconOut, meta.IconPng);
                hasIcon = true;
            }
            else if (File.Exists(iconOut))
            {
                hasIcon = true;
            }

            string pkgUrl = string.Format("https://github.com/{0}/releases/download/{1}/{2}", repoClean, tagClean, fileName);
            JsonObj prev = byId.ContainsKey(appId) ? byId[appId] : null;
            List<object> releases = new List<object>();
            List<object> prevRels = prev != null ? prev.GetList("releases") : null;

            string prevChangelog = prev != null ? prev.GetStr("changelog", "") : "";
            string changelog = prevChangelog.Length > 0 ? prevChangelog : ("Release v" + meta.Version);

            JsonObj relEntry = new JsonObj();
            relEntry["version"] = meta.Version;
            relEntry["size"] = (long)meta.PackageSize;
            relEntry["released_at"] = today;
            relEntry["changelog"] = changelog;
            releases.Add(relEntry);

            if (prevRels != null)
            {
                for (int r = 0; r < prevRels.Count && releases.Count < 12; r++)
                {
                    JsonObj ro = prevRels[r] as JsonObj;
                    if (ro != null && !string.Equals(ro.GetStr("version", ""), meta.Version, StringComparison.Ordinal))
                    {
                        releases.Add(ro);
                    }
                }
            }

            JsonObj rec = new JsonObj();
            rec["app_id"] = appId;
            rec["name"] = meta.Name;
            rec["version"] = meta.Version;
            rec["category"] = meta.Category;
            rec["developer_handle"] = prev != null ? prev.GetStr("developer_handle", developerHandle) : developerHandle;
            rec["summary"] = meta.Summary.Length > 0 ? meta.Summary : (prev != null ? prev.GetStr("summary", meta.Name) : meta.Name);
            rec["description"] = meta.Description.Length > 0 ? meta.Description : (prev != null ? prev.GetStr("description", meta.Summary) : meta.Summary);
            rec["changelog"] = changelog;
            rec["min_os_version"] = meta.MinOsVersion;
            rec["permissions"] = meta.Permissions;
            rec["website"] = prev != null ? prev.GetStr("website", "https://github.com/" + repoClean) : ("https://github.com/" + repoClean);
            rec["package_url"] = pkgUrl;
            rec["package_size"] = (long)meta.PackageSize;
            rec["package_sha256"] = meta.PackageSha256;
            rec["signature_status"] = meta.SignatureStatus;
            rec["downloads"] = prev != null ? prev.GetLong("downloads", 0) : 0L;
            rec["has_icon"] = hasIcon;
            rec["published"] = prev != null ? prev.GetBool("published", true) : true;
            rec["updated_at"] = today;
            rec["releases"] = releases;

            byId[appId] = rec;
            synced++;
        }

        List<JsonObj> ordered = new List<JsonObj>(byId.Values);
        ordered.Sort(delegate(JsonObj a, JsonObj b)
        {
            return string.Compare(a.GetStr("name", "").ToLowerInvariant(),
                b.GetStr("name", "").ToLowerInvariant(), StringComparison.Ordinal);
        });

        List<object> outApps = new List<object>(ordered.Count);
        for (int i = 0; i < ordered.Count; i++) outApps.Add(ordered[i]);

        JsonObj root = new JsonObj();
        root["apps"] = outApps;
        File.WriteAllText(Path.Combine(storeDir, "apps.json"), SerializeJson(root), Utf8NoBom);
        return synced;
    }

    private static string FormatAppRowKv(JsonObj app, JsonObj dev)
    {
        return string.Join("|", new string[]
        {
            "APP",
            SanitizePipe(app.GetStr("app_id", "")),
            SanitizePipe(app.GetStr("name", "")),
            SanitizePipe(app.GetStr("version", "")),
            SanitizePipe(app.GetStr("category", "Utilities")),
            SanitizePipe(dev.GetStr("handle", "")),
            SanitizePipe(dev.GetStr("display_name", "")),
            dev.GetBool("verified", false) ? "1" : "0",
            app.GetLong("downloads", 0).ToString(CultureInfo.InvariantCulture),
            app.GetLong("package_size", 0).ToString(CultureInfo.InvariantCulture),
            SanitizePipe(app.GetStr("signature_status", "Unsigned")),
            SanitizePipe(app.GetStr("summary", "")),
            app.GetBool("published", true) ? "1" : "0"
        });
    }

    private static string FormatDevRowKv(JsonObj dev, int appCount, long totalDownloads)
    {
        return string.Join("|", new string[]
        {
            "DEV",
            SanitizePipe(dev.GetStr("handle", "")),
            SanitizePipe(dev.GetStr("display_name", "")),
            dev.GetBool("verified", false) ? "1" : "0",
            SanitizePipe(dev.GetStr("country", "")),
            appCount.ToString(CultureInfo.InvariantCulture),
            totalDownloads.ToString(CultureInfo.InvariantCulture),
            SanitizePipe(dev.GetStr("bio", "")),
            SanitizePipe(dev.GetStr("website", ""))
        });
    }

    private static string FormatKvMap(Tuple<string, string>[] fields)
    {
        StringBuilder sb = new StringBuilder();
        for (int i = 0; i < fields.Length; i++)
        {
            sb.Append(fields[i].Item1).Append('=').Append(SanitizeLine(fields[i].Item2)).Append('\n');
        }
        return sb.ToString();
    }

    private static string RenderStaticPortalHtml(string repo)
    {
        string repoClean = (repo ?? "").Trim().Trim('/');
        string tpl =
            "<!DOCTYPE html>\n" +
            "<html lang=\"en\">\n" +
            "<head>\n" +
            "  <meta charset=\"utf-8\" />\n" +
            "  <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\" />\n" +
            "  <title>Artan OS \u2014 Store &amp; OTA Updates</title>\n" +
            "  <style>\n" +
            "    :root {\n" +
            "      --bg: #0b1220;\n" +
            "      --surface: rgba(20, 31, 52, 0.82);\n" +
            "      --border: rgba(148, 163, 184, 0.18);\n" +
            "      --text: #e2e8f0;\n" +
            "      --muted: #94a3b8;\n" +
            "      --accent: #38bdf8;\n" +
            "      --ok: #34d399;\n" +
            "    }\n" +
            "    * { box-sizing: border-box; }\n" +
            "    body {\n" +
            "      margin: 0;\n" +
            "      font-family: -apple-system, BlinkMacSystemFont, \"Segoe UI\", Roboto, sans-serif;\n" +
            "      background: radial-gradient(circle at top right, #172554 0%, var(--bg) 55%);\n" +
            "      color: var(--text);\n" +
            "      min-height: 100vh;\n" +
            "    }\n" +
            "    .wrap { max-width: 1040px; margin: 0 auto; padding: 36px 20px 64px; }\n" +
            "    header {\n" +
            "      display: flex; flex-wrap: wrap; justify-content: space-between; align-items: center;\n" +
            "      gap: 16px; margin-bottom: 28px;\n" +
            "    }\n" +
            "    h1 { margin: 0; font-size: 28px; letter-spacing: -0.02em; }\n" +
            "    .sub { color: var(--muted); margin: 6px 0 0; font-size: 14px; }\n" +
            "    .pill {\n" +
            "      display: inline-flex; align-items: center; gap: 8px;\n" +
            "      padding: 6px 12px; border-radius: 999px; font-size: 12px;\n" +
            "      background: rgba(56, 189, 248, 0.12); color: var(--accent);\n" +
            "      border: 1px solid rgba(56, 189, 248, 0.3); text-decoration: none;\n" +
            "    }\n" +
            "    .card {\n" +
            "      background: var(--surface); border: 1px solid var(--border);\n" +
            "      border-radius: 14px; padding: 18px 20px; margin-bottom: 16px;\n" +
            "      backdrop-filter: blur(12px);\n" +
            "    }\n" +
            "    .grid {\n" +
            "      display: grid; grid-template-columns: repeat(auto-fill, minmax(290px, 1fr));\n" +
            "      gap: 14px;\n" +
            "    }\n" +
            "    .sec-title { font-size: 16px; margin: 26px 0 12px; color: #f8fafc; }\n" +
            "    .meta { color: var(--muted); font-size: 13px; margin-top: 6px; }\n" +
            "    .badge-ok { color: var(--ok); font-size: 12px; }\n" +
            "    .btn {\n" +
            "      display: inline-block; margin-top: 12px; padding: 8px 14px; border-radius: 8px;\n" +
            "      background: var(--accent); color: #061322; font-weight: 600;\n" +
            "      font-size: 13px; text-decoration: none;\n" +
            "    }\n" +
            "    code {\n" +
            "      background: rgba(15, 23, 42, 0.8); padding: 2px 6px; border-radius: 6px;\n" +
            "      font-size: 12px; color: #cbd5e1;\n" +
            "    }\n" +
            "  </style>\n" +
            "</head>\n" +
            "<body>\n" +
            "  <div class=\"wrap\">\n" +
            "    <header>\n" +
            "      <div>\n" +
            "        <h1>Artan OS Store &amp; OTA Repository</h1>\n" +
            "        <p class=\"sub\">Static GitHub Pages &amp; GitHub Releases distribution for signed <code>.artapp</code> and <code>.artupd</code> packages.</p>\n" +
            "      </div>\n" +
            "      <a class=\"pill\" href=\"https://github.com/__REPO__\" target=\"_blank\" rel=\"noreferrer\">GitHub: __REPO__</a>\n" +
            "    </header>\n\n" +
            "    <div class=\"card\" id=\"ota-card\">\n" +
            "      <strong>System Updates (OTA)</strong>\n" +
            "      <div class=\"meta\" id=\"ota-status\">Checking published release channels...</div>\n" +
            "    </div>\n\n" +
            "    <h2 class=\"sec-title\">Applications</h2>\n" +
            "    <div class=\"grid\" id=\"apps-grid\">\n" +
            "      <div class=\"card\"><div class=\"meta\">Loading catalog...</div></div>\n" +
            "    </div>\n\n" +
            "    <h2 class=\"sec-title\">Developers</h2>\n" +
            "    <div class=\"grid\" id=\"devs-grid\">\n" +
            "      <div class=\"card\"><div class=\"meta\">Loading developers...</div></div>\n" +
            "    </div>\n" +
            "  </div>\n" +
            "  <script>\n" +
            "    const fmtBytes = (b) => b >= 1048576 ? (b / 1048576).toFixed(1) + ' MiB' : b >= 1024 ? Math.round(b / 1024) + ' KiB' : b + ' B';\n" +
            "    const esc = (s) => String(s || '').replace(/[&<>\"']/g, (c) => ({'&':'&amp;','<':'&lt;','>':'&gt;','\"':'&quot;',\"'\":'&#39;'}[c]));\n\n" +
            "    async function load() {\n" +
            "      try {\n" +
            "        const r = await fetch('./v1/updates/stable/release.json');\n" +
            "        if (r.ok) {\n" +
            "          const u = await r.json();\n" +
            "          document.getElementById('ota-status').innerHTML =\n" +
            "            `Stable channel: <strong>v${esc(u.version)}</strong> (${esc(u.released_at)}) &middot; ${fmtBytes(u.package_size)} &middot; ${esc(u.summary)} ` +\n" +
            "            `<br><a class=\"btn\" href=\"${esc(u.package_url)}\">Download .artupd</a>`;\n" +
            "        } else {\n" +
            "          document.getElementById('ota-status').textContent = 'No OTA release published on the stable channel yet.';\n" +
            "        }\n" +
            "      } catch (_) {\n" +
            "        document.getElementById('ota-status').textContent = 'No OTA release published on the stable channel yet.';\n" +
            "      }\n\n" +
            "      try {\n" +
            "        const r = await fetch('./v1/store/catalog.json');\n" +
            "        const data = r.ok ? await r.json() : { apps: [] };\n" +
            "        const apps = data.apps || [];\n" +
            "        const grid = document.getElementById('apps-grid');\n" +
            "        if (!apps.length) {\n" +
            "          grid.innerHTML = '<div class=\"card\"><div class=\"meta\">No applications published yet. Upload a <code>.artapp</code> release and update <code>store/apps.json</code>.</div></div>';\n" +
            "        } else {\n" +
            "          grid.innerHTML = apps.map((a) => `\n" +
            "            <div class=\"card\">\n" +
            "              <strong>${esc(a.name)}</strong> <span class=\"meta\">v${esc(a.version)}</span>\n" +
            "              <div class=\"meta\">@${esc(a.developer_handle)} ${a.developer_verified ? '&#10003;' : ''} &middot; ${esc(a.category)} &middot; ${fmtBytes(a.package_size)}</div>\n" +
            "              <p class=\"meta\">${esc(a.summary)}</p>\n" +
            "              <div class=\"badge-ok\">${esc(a.signature_status)}</div>\n" +
            "              <a class=\"btn\" href=\"${esc(a.package_url)}\">Download .artapp</a>\n" +
            "            </div>`).join('');\n" +
            "        }\n" +
            "      } catch (_) {}\n\n" +
            "      try {\n" +
            "        const r = await fetch('./v1/store/developers.json');\n" +
            "        const data = r.ok ? await r.json() : { developers: [] };\n" +
            "        const devs = data.developers || [];\n" +
            "        const grid = document.getElementById('devs-grid');\n" +
            "        grid.innerHTML = devs.map((d) => `\n" +
            "          <div class=\"card\">\n" +
            "            <strong>${esc(d.display_name)}</strong> ${d.verified ? '<span class=\"badge-ok\">&#10003;</span>' : ''}\n" +
            "            <div class=\"meta\">@${esc(d.handle)}${d.country ? ' &middot; ' + esc(d.country) : ''} &middot; ${d.app_count} app(s)</div>\n" +
            "            <p class=\"meta\">${esc(d.bio)}</p>\n" +
            "          </div>`).join('') || '<div class=\"card\"><div class=\"meta\">No developers registered.</div></div>';\n" +
            "      } catch (_) {}\n" +
            "    }\n" +
            "    load();\n" +
            "  </script>\n" +
            "</body>\n" +
            "</html>\n";
        return tpl.Replace("__REPO__", repoClean);
    }

    public static string BuildStaticSite(string storeDir, string outDir, string repo)
    {
        List<JsonObj> devs;
        List<JsonObj> apps;
        LoadRegistry(storeDir, out devs, out apps);
        Dictionary<string, JsonObj> devMap = ValidateRegistryInternal(storeDir, devs, apps);

        if (Directory.Exists(outDir)) Directory.Delete(outDir, true);

        string storeOut = Path.Combine(outDir, "v1", "store");
        string appsOut = Path.Combine(storeOut, "apps");
        string devsOut = Path.Combine(storeOut, "developers");
        string iconsOut = Path.Combine(storeOut, "icons");
        string updatesOut = Path.Combine(outDir, "v1", "updates");

        Directory.CreateDirectory(appsOut);
        Directory.CreateDirectory(devsOut);
        Directory.CreateDirectory(iconsOut);
        Directory.CreateDirectory(updatesOut);

        File.WriteAllText(Path.Combine(outDir, ".nojekyll"), "", Utf8NoBom);
        File.WriteAllText(Path.Combine(outDir, "index.html"), RenderStaticPortalHtml(repo), Utf8NoBom);

        List<JsonObj> publishedApps = new List<JsonObj>();
        for (int i = 0; i < apps.Count; i++)
        {
            if (apps[i].GetBool("published", true)) publishedApps.Add(apps[i]);
        }
        publishedApps.Sort(delegate(JsonObj a, JsonObj b)
        {
            return string.Compare(a.GetStr("name", "").ToLowerInvariant(),
                b.GetStr("name", "").ToLowerInvariant(), StringComparison.Ordinal);
        });

        string srcIcons = Path.Combine(storeDir, "icons");
        if (Directory.Exists(srcIcons))
        {
            string[] pngs = Directory.GetFiles(srcIcons, "*.png");
            for (int i = 0; i < pngs.Length; i++)
            {
                File.Copy(pngs[i], Path.Combine(iconsOut, Path.GetFileName(pngs[i])), true);
            }
        }

        List<string> catalogKvLines = new List<string>();
        List<object> catalogJsonItems = new List<object>();
        Dictionary<string, List<JsonObj>> appsByDev = new Dictionary<string, List<JsonObj>>(StringComparer.Ordinal);
        foreach (string h in devMap.Keys) appsByDev[h] = new List<JsonObj>();

        for (int i = 0; i < publishedApps.Count; i++)
        {
            JsonObj app = publishedApps[i];
            JsonObj dev = devMap[app.GetStr("developer_handle", "")];
            appsByDev[dev.GetStr("handle", "")].Add(app);
            catalogKvLines.Add(FormatAppRowKv(app, dev));

            string appId = app.GetStr("app_id", "");
            bool hasIcon = app.GetBool("has_icon", false) || File.Exists(Path.Combine(iconsOut, appId + ".png"));
            string summary = app.GetStr("summary", "");
            string updatedAt = app.GetStr("updated_at", UtcDate());
            List<object> rels = app.GetList("releases") ?? new List<object>();

            JsonObj enriched = new JsonObj();
            enriched["app_id"] = appId;
            enriched["name"] = app.GetStr("name", "");
            enriched["version"] = app.GetStr("version", "");
            enriched["category"] = app.GetStr("category", "Utilities");
            enriched["summary"] = summary;
            enriched["description"] = app.GetStr("description", summary);
            enriched["changelog"] = app.GetStr("changelog", "");
            enriched["min_os_version"] = app.GetStr("min_os_version", "1.0.0.2701");
            enriched["permissions"] = app.GetStr("permissions", "");
            enriched["website"] = app.GetStr("website", "");
            enriched["developer_handle"] = dev.GetStr("handle", "");
            enriched["developer_name"] = dev.GetStr("display_name", "");
            enriched["developer_verified"] = dev.GetBool("verified", false);
            enriched["package_url"] = app.GetStr("package_url", "");
            enriched["package_size"] = app.GetLong("package_size", 0);
            enriched["package_sha256"] = app.GetStr("package_sha256", "").ToLowerInvariant();
            enriched["signature_status"] = app.GetStr("signature_status", "Unsigned");
            enriched["downloads"] = app.GetLong("downloads", 0);
            enriched["has_icon"] = hasIcon;
            enriched["updated_at"] = updatedAt;
            enriched["releases"] = rels;
            catalogJsonItems.Add(enriched);

            string detailLines = FormatKvMap(new Tuple<string, string>[]
            {
                Tuple.Create("app_id", enriched.GetStr("app_id", "")),
                Tuple.Create("name", enriched.GetStr("name", "")),
                Tuple.Create("version", enriched.GetStr("version", "")),
                Tuple.Create("category", enriched.GetStr("category", "")),
                Tuple.Create("summary", enriched.GetStr("summary", "")),
                Tuple.Create("description", enriched.GetStr("description", "")),
                Tuple.Create("changelog", enriched.GetStr("changelog", "")),
                Tuple.Create("min_os_version", enriched.GetStr("min_os_version", "")),
                Tuple.Create("permissions", enriched.GetStr("permissions", "")),
                Tuple.Create("website", enriched.GetStr("website", "")),
                Tuple.Create("developer_handle", enriched.GetStr("developer_handle", "")),
                Tuple.Create("developer_name", enriched.GetStr("developer_name", "")),
                Tuple.Create("developer_verified", enriched.GetBool("developer_verified", false) ? "1" : "0"),
                Tuple.Create("package_url", enriched.GetStr("package_url", "")),
                Tuple.Create("package_size", enriched.GetLong("package_size", 0).ToString(CultureInfo.InvariantCulture)),
                Tuple.Create("package_sha256", enriched.GetStr("package_sha256", "")),
                Tuple.Create("signature_status", enriched.GetStr("signature_status", "")),
                Tuple.Create("downloads", enriched.GetLong("downloads", 0).ToString(CultureInfo.InvariantCulture)),
                Tuple.Create("has_icon", hasIcon ? "1" : "0"),
                Tuple.Create("updated_at", updatedAt)
            });

            List<string> relRows = new List<string>();
            for (int r = 0; r < rels.Count; r++)
            {
                JsonObj rel = rels[r] as JsonObj;
                if (rel == null) continue;
                relRows.Add(string.Join("|", new string[]
                {
                    "RELEASE",
                    SanitizePipe(rel.GetStr("version", enriched.GetStr("version", ""))),
                    rel.GetLong("size", enriched.GetLong("package_size", 0)).ToString(CultureInfo.InvariantCulture),
                    SanitizePipe(rel.GetStr("released_at", updatedAt)),
                    SanitizePipe(rel.GetStr("changelog", ""))
                }));
            }
            if (relRows.Count > 0) detailLines += string.Join("\n", relRows.ToArray()) + "\n";

            string safeId = Uri.EscapeDataString(appId);
            File.WriteAllText(Path.Combine(appsOut, safeId + ".kv"), detailLines, Utf8NoBom);
            File.WriteAllText(Path.Combine(appsOut, safeId + ".json"), SerializeJson(enriched), Utf8NoBom);
        }

        File.WriteAllText(
            Path.Combine(storeOut, "catalog.kv"),
            catalogKvLines.Count > 0 ? (string.Join("\n", catalogKvLines.ToArray()) + "\n") : "",
            Utf8NoBom);

        JsonObj catalogDoc = new JsonObj();
        catalogDoc["apps"] = catalogJsonItems;
        File.WriteAllText(Path.Combine(storeOut, "catalog.json"), SerializeJson(catalogDoc), Utf8NoBom);

        List<string> devKvLines = new List<string>();
        List<object> devJsonItems = new List<object>();

        for (int i = 0; i < devs.Count; i++)
        {
            JsonObj dev = devs[i];
            string handle = dev.GetStr("handle", "");
            List<JsonObj> owned = appsByDev.ContainsKey(handle) ? appsByDev[handle] : new List<JsonObj>();
            int appCount = owned.Count;
            long totalDls = 0;
            for (int j = 0; j < owned.Count; j++) totalDls += owned[j].GetLong("downloads", 0);

            devKvLines.Add(FormatDevRowKv(dev, appCount, totalDls));

            JsonObj devRecord = new JsonObj();
            devRecord["handle"] = handle;
            devRecord["display_name"] = dev.GetStr("display_name", "");
            devRecord["verified"] = dev.GetBool("verified", false);
            devRecord["bio"] = dev.GetStr("bio", "");
            devRecord["website"] = dev.GetStr("website", "");
            devRecord["country"] = dev.GetStr("country", "");
            devRecord["ed25519_pubkey"] = dev.GetStr("ed25519_pubkey", "");
            devRecord["created_at"] = dev.GetStr("created_at", "");
            devRecord["app_count"] = (long)appCount;
            devRecord["total_downloads"] = totalDls;
            devJsonItems.Add(devRecord);

            string pageKv = FormatKvMap(new Tuple<string, string>[]
            {
                Tuple.Create("handle", devRecord.GetStr("handle", "")),
                Tuple.Create("display_name", devRecord.GetStr("display_name", "")),
                Tuple.Create("verified", devRecord.GetBool("verified", false) ? "1" : "0"),
                Tuple.Create("bio", devRecord.GetStr("bio", "")),
                Tuple.Create("website", devRecord.GetStr("website", "")),
                Tuple.Create("country", devRecord.GetStr("country", "")),
                Tuple.Create("ed25519_pubkey", devRecord.GetStr("ed25519_pubkey", "")),
                Tuple.Create("created_at", devRecord.GetStr("created_at", "")),
                Tuple.Create("app_count", appCount.ToString(CultureInfo.InvariantCulture)),
                Tuple.Create("total_downloads", totalDls.ToString(CultureInfo.InvariantCulture))
            });
            if (owned.Count > 0)
            {
                List<string> ownedRows = new List<string>(owned.Count);
                for (int j = 0; j < owned.Count; j++) ownedRows.Add(FormatAppRowKv(owned[j], dev));
                pageKv += string.Join("\n", ownedRows.ToArray()) + "\n";
            }

            JsonObj devPageDoc = new JsonObj();
            for (int k = 0; k < devRecord.Keys.Count; k++)
            {
                string key = devRecord.Keys[k];
                devPageDoc[key] = devRecord.Map[key];
            }
            List<object> ownedObj = new List<object>(owned.Count);
            for (int j = 0; j < owned.Count; j++) ownedObj.Add(owned[j]);
            devPageDoc["apps"] = ownedObj;

            string safeH = Uri.EscapeDataString(handle);
            File.WriteAllText(Path.Combine(devsOut, safeH + ".kv"), pageKv, Utf8NoBom);
            File.WriteAllText(Path.Combine(devsOut, safeH + ".json"), SerializeJson(devPageDoc), Utf8NoBom);
        }

        File.WriteAllText(
            Path.Combine(storeOut, "developers.kv"),
            devKvLines.Count > 0 ? (string.Join("\n", devKvLines.ToArray()) + "\n") : "",
            Utf8NoBom);

        JsonObj devsDoc = new JsonObj();
        devsDoc["developers"] = devJsonItems;
        File.WriteAllText(Path.Combine(storeOut, "developers.json"), SerializeJson(devsDoc), Utf8NoBom);

        string srcUpdates = Path.Combine(storeDir, "updates");
        List<string> copiedChannels = new List<string>();
        string[] channels = new string[] { "stable", "beta" };
        for (int i = 0; i < channels.Length; i++)
        {
            string ch = channels[i];
            string chSrc = Path.Combine(srcUpdates, ch);
            string chDst = Path.Combine(updatesOut, ch);
            string manifest = Path.Combine(chSrc, "manifest.cfg");
            string relJson = Path.Combine(chSrc, "release.json");
            if (File.Exists(manifest) || File.Exists(relJson))
            {
                Directory.CreateDirectory(chDst);
                if (File.Exists(manifest)) File.Copy(manifest, Path.Combine(chDst, "manifest.cfg"), true);
                if (File.Exists(relJson)) File.Copy(relJson, Path.Combine(chDst, "release.json"), true);
                copiedChannels.Add(ch);
            }
        }

        string chText = copiedChannels.Count > 0
            ? ("['" + string.Join("', '", copiedChannels.ToArray()) + "']")
            : "['none']";
        return string.Format(
            "[GH-STORE] Built static site in {0}: {1} app(s), {2} developer(s), OTA channels={3}",
            outDir, publishedApps.Count, devs.Count, chText);
    }
}
