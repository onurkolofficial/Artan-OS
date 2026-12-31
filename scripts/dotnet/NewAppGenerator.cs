// ============================================================================
// Artan OS Zero-Dependency .NET MVC Application Template Generator
// (`scripts/dotnet/NewAppGenerator.cs`)
//
// Pure C# 5 equivalent of `scripts/lib/new_app.py`. Scaffolds a standalone
// `#![no_std]` + `alloc` Ring 3 Artan OS MVC application ready for `build-app`
// with all 5 layout presets (`csd`, `tabs`, `sidebar`, `split`, `cli`) and a
// pure-.NET 48x48 RGBA PNG icon generator.
// ============================================================================

using System;
using System.Collections.Generic;
using System.IO;
using System.IO.Compression;
using System.Text;
using System.Text.RegularExpressions;

public static class NewAppGenerator
{
    private static readonly UTF8Encoding Utf8NoBom = new UTF8Encoding(false);

    public static string SanitizeSlug(string raw)
    {
        string s = (raw ?? "").Trim().ToLowerInvariant().Replace('-', '_').Replace(' ', '_');
        s = Regex.Replace(s, "[^a-z0-9_]", "");
        s = Regex.Replace(s, "_+", "_").Trim('_');
        if (s.StartsWith("artan_", StringComparison.Ordinal))
        {
            s = s.Substring("artan_".Length);
        }
        if (string.IsNullOrEmpty(s) || char.IsDigit(s[0]))
        {
            throw new ArgumentException(
                string.Format("Invalid app name '{0}': must contain letters and not start with a digit.", raw));
        }
        return s;
    }

    public static string DefaultTitle(string slug)
    {
        string[] parts = slug.Split(new char[] { '_' }, StringSplitOptions.RemoveEmptyEntries);
        for (int i = 0; i < parts.Length; i++)
        {
            string p = parts[i];
            parts[i] = char.ToUpperInvariant(p[0]) + (p.Length > 1 ? p.Substring(1) : "");
        }
        return string.Join(" ", parts);
    }

    public static string RelPosix(string targetPath, string baseDir)
    {
        string fullTarget = Path.GetFullPath(targetPath).TrimEnd(Path.DirectorySeparatorChar, Path.AltDirectorySeparatorChar);
        string fullBase = Path.GetFullPath(baseDir).TrimEnd(Path.DirectorySeparatorChar, Path.AltDirectorySeparatorChar);

        string rootTarget = Path.GetPathRoot(fullTarget);
        string rootBase = Path.GetPathRoot(fullBase);
        if (!string.Equals(rootTarget, rootBase, StringComparison.OrdinalIgnoreCase))
        {
            return fullTarget.Replace('\\', '/');
        }

        string[] tSegs = fullTarget.Substring(rootTarget.Length).Split(new char[] { '\\', '/' }, StringSplitOptions.RemoveEmptyEntries);
        string[] bSegs = fullBase.Substring(rootBase.Length).Split(new char[] { '\\', '/' }, StringSplitOptions.RemoveEmptyEntries);

        int common = 0;
        int minLen = Math.Min(tSegs.Length, bSegs.Length);
        while (common < minLen && string.Equals(tSegs[common], bSegs[common], StringComparison.OrdinalIgnoreCase))
        {
            common++;
        }

        List<string> rel = new List<string>();
        for (int i = common; i < bSegs.Length; i++) rel.Add("..");
        for (int i = common; i < tSegs.Length; i++) rel.Add(tSegs[i]);
        return rel.Count == 0 ? "." : string.Join("/", rel.ToArray());
    }

    private static void WriteText(string path, string content)
    {
        string parent = Path.GetDirectoryName(path);
        if (!string.IsNullOrEmpty(parent)) Directory.CreateDirectory(parent);
        string lf = content.Replace("\r\n", "\n");
        File.WriteAllText(path, lf, Utf8NoBom);
    }

    // ========================================================================
    // Pure-.NET 48x48 RGBA PNG Generator (RFC 1950 zlib + PNG CRC32)
    // ========================================================================
    private static uint Crc32(byte[] data, int offset, int count)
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

    private static uint Adler32(byte[] data)
    {
        const uint ModAdler = 65521u;
        uint a = 1u;
        uint b = 0u;
        for (int i = 0; i < data.Length; i++)
        {
            a = (a + data[i]) % ModAdler;
            b = (b + a) % ModAdler;
        }
        return (b << 16) | a;
    }

    private static void WriteBeU32(byte[] buf, int off, uint v)
    {
        buf[off + 0] = (byte)((v >> 24) & 0xFF);
        buf[off + 1] = (byte)((v >> 16) & 0xFF);
        buf[off + 2] = (byte)((v >> 8) & 0xFF);
        buf[off + 3] = (byte)(v & 0xFF);
    }

    private static byte[] ZlibCompress(byte[] raw)
    {
        byte[] deflated;
        using (MemoryStream ms = new MemoryStream())
        {
            using (DeflateStream ds = new DeflateStream(ms, CompressionMode.Compress, true))
            {
                ds.Write(raw, 0, raw.Length);
            }
            deflated = ms.ToArray();
        }
        byte[] zlib = new byte[2 + deflated.Length + 4];
        zlib[0] = 0x78;
        zlib[1] = 0x9C;
        Buffer.BlockCopy(deflated, 0, zlib, 2, deflated.Length);
        WriteBeU32(zlib, 2 + deflated.Length, Adler32(raw));
        return zlib;
    }

    private static byte[] MakePngChunk(string tagAscii, byte[] payload)
    {
        byte[] tag = Encoding.ASCII.GetBytes(tagAscii);
        byte[] crcIn = new byte[4 + payload.Length];
        Buffer.BlockCopy(tag, 0, crcIn, 0, 4);
        if (payload.Length > 0) Buffer.BlockCopy(payload, 0, crcIn, 4, payload.Length);
        uint crc = Crc32(crcIn, 0, crcIn.Length);

        byte[] chunk = new byte[12 + payload.Length];
        WriteBeU32(chunk, 0, (uint)payload.Length);
        Buffer.BlockCopy(crcIn, 0, chunk, 4, crcIn.Length);
        WriteBeU32(chunk, 4 + crcIn.Length, crc);
        return chunk;
    }

    private static void GenerateIconPng(string path)
    {
        const int w = 48;
        const int h = 48;
        const int pad = 4;
        const int rad = 10;

        byte[] rows = new byte[h * (1 + w * 4)];
        int pos = 0;
        for (int y = 0; y < h; y++)
        {
            rows[pos++] = 0; // PNG filter 0 (None)
            for (int x = 0; x < w; x++)
            {
                bool inX = x >= pad && x < w - pad;
                bool inY = y >= pad && y < h - pad;
                bool inside = false;
                if (inX && inY)
                {
                    int cx = Math.Min(Math.Max(x, pad + rad), w - pad - 1 - rad);
                    int cy = Math.Min(Math.Max(y, pad + rad), h - pad - 1 - rad);
                    int dx = x - cx;
                    int dy = y - cy;
                    inside = (dx * dx + dy * dy) <= (rad * rad);
                }
                if (!inside)
                {
                    rows[pos++] = 0;
                    rows[pos++] = 0;
                    rows[pos++] = 0;
                    rows[pos++] = 0;
                }
                else
                {
                    int t = ((y - pad) * 255) / (h - pad * 2);
                    byte r = (byte)(38 + (t * 22) / 255);
                    byte g = (byte)(116 + (t * 26) / 255);
                    byte b = (byte)(242 - (t * 28) / 255);
                    int dc = Math.Abs(x - 24) + Math.Abs(y - 24);
                    if (dc >= 7 && dc <= 10)
                    {
                        rows[pos++] = 244;
                        rows[pos++] = 248;
                        rows[pos++] = 255;
                        rows[pos++] = 255;
                    }
                    else
                    {
                        rows[pos++] = r;
                        rows[pos++] = g;
                        rows[pos++] = b;
                        rows[pos++] = 255;
                    }
                }
            }
        }

        byte[] ihdr = new byte[13];
        WriteBeU32(ihdr, 0, w);
        WriteBeU32(ihdr, 4, h);
        ihdr[8] = 8; // bit depth
        ihdr[9] = 6; // RGBA
        ihdr[10] = 0;
        ihdr[11] = 0;
        ihdr[12] = 0;

        byte[] idat = ZlibCompress(rows);
        byte[] sig = new byte[] { 0x89, (byte)'P', (byte)'N', (byte)'G', 0x0D, 0x0A, 0x1A, 0x0A };
        byte[] cIhdr = MakePngChunk("IHDR", ihdr);
        byte[] cIdat = MakePngChunk("IDAT", idat);
        byte[] cIend = MakePngChunk("IEND", new byte[0]);

        string parent = Path.GetDirectoryName(path);
        if (!string.IsNullOrEmpty(parent)) Directory.CreateDirectory(parent);
        using (FileStream fs = new FileStream(path, FileMode.Create, FileAccess.Write, FileShare.None))
        {
            fs.Write(sig, 0, sig.Length);
            fs.Write(cIhdr, 0, cIhdr.Length);
            fs.Write(cIdat, 0, cIdat.Length);
            fs.Write(cIend, 0, cIend.Length);
        }
    }

    public static string Scaffold(
        string rootDir,
        string name,
        string layout,
        string appId,
        string title,
        string category,
        string author,
        string outDir,
        bool force)
    {
        string lay = (layout ?? "csd").Trim().ToLowerInvariant();
        if (lay != "csd" && lay != "tabs" && lay != "sidebar" && lay != "split" && lay != "cli")
        {
            throw new ArgumentException("Unsupported layout '" + layout + "': expected csd, tabs, sidebar, split, or cli.");
        }

        string slug = SanitizeSlug(name);
        string resolvedId = !string.IsNullOrWhiteSpace(appId) ? appId.Trim() : ("com.example." + slug);
        string resolvedTitle = !string.IsNullOrWhiteSpace(title) ? title.Trim() : DefaultTitle(slug);
        string resolvedCat = !string.IsNullOrWhiteSpace(category) ? category.Trim() : "Utilities";
        string resolvedAuthor = !string.IsNullOrWhiteSpace(author) ? author.Trim() : "Artan Developer";
        string baseOut = !string.IsNullOrWhiteSpace(outDir) ? outDir : "apps";
        if (!Path.IsPathRooted(baseOut))
        {
            baseOut = Path.Combine(rootDir, baseOut);
        }

        string appDir = Path.GetFullPath(Path.Combine(baseOut, "artan_" + slug));
        if (Directory.Exists(appDir) && !force)
        {
            throw new InvalidOperationException(
                "Target directory already exists: " + appDir + " (pass -Force / --force to overwrite)");
        }

        RenderCommonFiles(appDir, rootDir, slug, resolvedId, resolvedTitle, resolvedCat, resolvedAuthor, lay);
        if (lay == "cli")
        {
            RenderCliSources(appDir, slug, resolvedId, resolvedTitle);
        }
        else
        {
            RenderGuiSources(appDir, slug, resolvedId, resolvedTitle, lay);
        }

        return appDir;
    }

    private static void RenderCommonFiles(
        string appDir,
        string rootDir,
        string slug,
        string appId,
        string title,
        string category,
        string author,
        string layout)
    {
        bool isCli = layout == "cli";
        string pkgName = "artan-" + slug.Replace('_', '-');
        string libartanRel = RelPosix(Path.Combine(rootDir, "sdk", "libartan"), appDir);
        string libartanUiRel = RelPosix(Path.Combine(rootDir, "sdk", "libartan-ui"), appDir);
        string linkerRel = RelPosix(Path.Combine(rootDir, "sdk", "libartan", "linker.ld"), appDir);

        WriteText(Path.Combine(appDir, ".cargo", "config.toml"),
            "[target.x86_64-unknown-none]\n" +
            "rustflags = [\n" +
            "    \"-C\", \"link-arg=-T" + linkerRel + "\",\n" +
            "    \"-C\", \"relocation-model=static\",\n" +
            "]\n");

        string uiDep = isCli ? "" : ("libartan-ui = { path = \"" + libartanUiRel + "\" }\n");
        string kindDesc = isCli ? "console utility" : ("Artan MVC (" + layout + ") GUI application");

        WriteText(Path.Combine(appDir, "Cargo.toml"),
            "[package]\n" +
            "name = \"" + pkgName + "\"\n" +
            "version = \"1.0.0\"\n" +
            "edition = \"2021\"\n" +
            "authors = [\"" + author + "\"]\n" +
            "license = \"MIT\"\n" +
            "description = \"Standalone Ring 3 " + title + " " + kindDesc + " for Artan OS.\"\n\n" +
            "[[bin]]\n" +
            "name = \"" + slug + "\"\n" +
            "path = \"src/main.rs\"\n\n" +
            "[dependencies]\n" +
            "libartan = { path = \"" + libartanRel + "\" }\n" +
            uiDep + "\n" +
            "[workspace]\n\n" +
            "[profile.dev]\n" +
            "panic = \"abort\"\n" +
            "opt-level = 2\n" +
            "strip = true\n\n" +
            "[profile.release]\n" +
            "panic = \"abort\"\n" +
            "opt-level = 2\n" +
            "lto = true\n" +
            "strip = true\n");

        string iconLine = isCli ? "" : "icon=assets/icon.png\n";
        WriteText(Path.Combine(appDir, "app.manifest"),
            "# Artan OS Application Package Manifest (.artapp)\n" +
            "id=" + appId + "\n" +
            "name=" + title + "\n" +
            "name_key=" + slug + ".title\n" +
            "version=1.0.0.2701\n" +
            "category=" + category + "\n" +
            "author=" + author + "\n" +
            "description=" + title + " application for Artan OS\n" +
            "description_key=" + slug + ".description\n" +
            "entry=" + slug + "\n" +
            "min_os_version=1.0.0.2701\n" +
            iconLine +
            "permissions=storage.appdata\n" +
            "help_summary=" + title + " application for Artan OS\n" +
            "help_usage=" + slug + "\n" +
            "help_details=Standalone Ring 3 " + title + " " + kindDesc + " resolved automatically via $PATHS.\n" +
            "help_examples=" + slug + "|open " + slug + "\n");

        if (!isCli)
        {
            GenerateIconPng(Path.Combine(appDir, "assets", "icon.png"));
        }

        WriteText(Path.Combine(appDir, "locales", "en-US.artloc"),
            "# " + title + " Localization (English)\n" +
            "@format=artloc/1\n" +
            "@locale=en-US\n" +
            "@name=English\n" +
            "@fallback=en-US\n\n" +
            "[" + slug + "]\n" +
            "title=" + title + "\n" +
            "description=" + title + " application for Artan OS\n" +
            "tab.home=Home\n" +
            "tab.details=Details\n" +
            "action.increment=Increment\n" +
            "action.reset=Reset\n" +
            "tooltip.increment=Increase saved counter (+1)\n" +
            "tooltip.reset=Reset counter back to 0\n" +
            "status.ready=Ready\n");

        WriteText(Path.Combine(appDir, "locales", "tr-TR.artloc"),
            "# " + title + " Yerelle\u015ftirmesi (T\u00fcrk\u00e7e)\n" +
            "@format=artloc/1\n" +
            "@locale=tr-TR\n" +
            "@name=T\u00fcrk\u00e7e\n" +
            "@fallback=en-US\n\n" +
            "[" + slug + "]\n" +
            "title=" + title + "\n" +
            "description=Artan OS i\u00e7in " + title + " uygulamas\u0131\n" +
            "tab.home=Ana Sayfa\n" +
            "tab.details=Ayr\u0131nt\u0131lar\n" +
            "action.increment=Art\u0131r\n" +
            "action.reset=S\u0131f\u0131rla\n" +
            "tooltip.increment=Kay\u0131tl\u0131 sayac\u0131 art\u0131r (+1)\n" +
            "tooltip.reset=Sayac\u0131 0 de\u011ferine s\u0131f\u0131rla\n" +
            "status.ready=Haz\u0131r\n");
    }

    private static void RenderCliSources(string appDir, string slug, string appId, string title)
    {
        WriteText(Path.Combine(appDir, "src", "main.rs"),
            "//! # " + title + " (`" + slug + ".artapp` \u2014 Ring 3 CLI Application)\n\n" +
            "#![no_std]\n" +
            "#![no_main]\n" +
            "#![allow(non_snake_case)]\n\n" +
            "extern crate alloc;\n\n" +
            "mod app;\n" +
            "mod controllers;\n" +
            "mod data;\n" +
            "mod models;\n\n" +
            "libartan::entry_point!(app::run);\n");

        WriteText(Path.Combine(appDir, "src", "data", "mod.rs"), "pub mod app_store;\n");
        WriteText(Path.Combine(appDir, "src", "data", "app_store.rs"),
            "use alloc::format;\n\n" +
            "use libartan::settings::AppSettings;\n\n" +
            "use crate::models::app_model::APP_ID;\n\n" +
            "pub fn load_run_count() -> u32 {\n" +
            "    let settings = AppSettings::load(APP_ID);\n" +
            "    settings\n" +
            "        .get(\"runs\")\n" +
            "        .and_then(|v| v.parse::<u32>().ok())\n" +
            "        .unwrap_or(0)\n" +
            "}\n\n" +
            "pub fn save_run_count(runs: u32) {\n" +
            "    let mut settings = AppSettings::load(APP_ID);\n" +
            "    settings.set(\"runs\", format!(\"{}\", runs));\n" +
            "    let _ = settings.save();\n" +
            "}\n");

        WriteText(Path.Combine(appDir, "src", "models", "mod.rs"), "pub mod app_model;\n");
        WriteText(Path.Combine(appDir, "src", "models", "app_model.rs"),
            "pub const APP_ID: &str = \"" + appId + "\";\n" +
            "pub const LOCALE_NS: &str = \"" + slug + "\";\n\n" +
            "pub struct CliModel {\n" +
            "    pub runs: u32,\n" +
            "}\n\n" +
            "impl CliModel {\n" +
            "    pub fn new(runs: u32) -> Self {\n" +
            "        Self { runs }\n" +
            "    }\n" +
            "}\n");

        WriteText(Path.Combine(appDir, "src", "controllers", "mod.rs"), "pub mod app_controller;\n");
        WriteText(Path.Combine(appDir, "src", "controllers", "app_controller.rs"),
            "use libartan::locale::LocaleCatalog;\n" +
            "use libartan::println;\n\n" +
            "use crate::data::app_store;\n" +
            "use crate::models::app_model::{CliModel, APP_ID, LOCALE_NS};\n\n" +
            "pub fn execute(args: &str) -> i32 {\n" +
            "    let loc = LocaleCatalog::for_current_app(APP_ID);\n" +
            "    let title = loc.tr(&alloc::format!(\"{}.title\", LOCALE_NS), \"" + title + "\");\n" +
            "    let mut model = CliModel::new(app_store::load_run_count());\n\n" +
            "    let clean = args.trim();\n" +
            "    if clean == \"--reset\" {\n" +
            "        app_store::save_run_count(0);\n" +
            "        println!(\"[{}] Counter reset to 0.\", title);\n" +
            "        return 0;\n" +
            "    }\n\n" +
            "    model.runs = model.runs.saturating_add(1);\n" +
            "    app_store::save_run_count(model.runs);\n" +
            "    if clean.is_empty() {\n" +
            "        println!(\"[{}] Run #{} (pass --reset to clear)\", title, model.runs);\n" +
            "    } else {\n" +
            "        println!(\"[{}] Run #{} \u2014 args: '{}'\", title, model.runs, clean);\n" +
            "    }\n" +
            "    0\n" +
            "}\n");

        WriteText(Path.Combine(appDir, "src", "app.rs"),
            "use crate::controllers::app_controller;\n\n" +
            "pub fn run(args: &str) -> i32 {\n" +
            "    app_controller::execute(args)\n" +
            "}\n");
    }

    private static void RenderGuiSources(string appDir, string slug, string appId, string title, string layout)
    {
        WriteText(Path.Combine(appDir, "src", "main.rs"),
            "//! # " + title + " (`" + slug + ".artapp` \u2014 Artan MVC `" + layout + "` Application)\n\n" +
            "#![no_std]\n" +
            "#![no_main]\n" +
            "#![allow(non_snake_case)]\n\n" +
            "extern crate alloc;\n\n" +
            "mod app;\n" +
            "mod controllers;\n" +
            "mod data;\n" +
            "mod id;\n" +
            "mod layouts;\n" +
            "mod models;\n" +
            "mod views;\n\n" +
            "libartan::entry_point!(app::run);\n");

        // 1. id.rs
        string extraIds = layout == "sidebar"
            ? "    NAV_HOME    = \"nav.home\",\n    NAV_DETAILS = \"nav.details\",\n"
            : "";
        WriteText(Path.Combine(appDir, "src", "id.rs"),
            "//! Compile-time UI element identifiers usable with both\n" +
            "//! `tree.getById(id::BTN_PRIMARY)` and `tree.getById(\"main.btn_primary\")`.\n\n" +
            "use libartan_ui::artan_ids;\n\n" +
            "artan_ids! {\n" +
            "    CONTENT_CARD = \"main.content_card\",\n" +
            "    BTN_PRIMARY  = \"main.btn_primary\",\n" +
            "    BTN_RESET    = \"main.btn_reset\",\n" +
            extraIds + "}\n");

        // 2. data/
        WriteText(Path.Combine(appDir, "src", "data", "mod.rs"), "pub mod app_store;\n");
        WriteText(Path.Combine(appDir, "src", "data", "app_store.rs"),
            "use alloc::format;\n\n" +
            "use libartan::settings::AppSettings;\n\n" +
            "use crate::models::app_model::APP_ID;\n\n" +
            "pub fn load_counter() -> u32 {\n" +
            "    let settings = AppSettings::load(APP_ID);\n" +
            "    settings\n" +
            "        .get(\"counter\")\n" +
            "        .and_then(|v| v.parse::<u32>().ok())\n" +
            "        .unwrap_or(0)\n" +
            "}\n\n" +
            "pub fn save_counter(counter: u32) {\n" +
            "    let mut settings = AppSettings::load(APP_ID);\n" +
            "    settings.set(\"counter\", format!(\"{}\", counter));\n" +
            "    let _ = settings.save();\n" +
            "}\n");

        // 3. models/
        WriteText(Path.Combine(appDir, "src", "models", "mod.rs"), "pub mod app_model;\n");
        string routeBlock = "";
        if (layout == "tabs")
        {
            routeBlock =
                "\n#[derive(Debug, Clone, Copy, PartialEq, Eq)]\n" +
                "pub enum AppRoute {\n" +
                "    Home,\n" +
                "    Details,\n" +
                "}\n\n" +
                "impl AppRoute {\n" +
                "    pub fn from_index(idx: usize) -> Self {\n" +
                "        match idx {\n" +
                "            1 => Self::Details,\n" +
                "            _ => Self::Home,\n" +
                "        }\n" +
                "    }\n\n" +
                "    pub fn index(self) -> usize {\n" +
                "        match self {\n" +
                "            Self::Home => 0,\n" +
                "            Self::Details => 1,\n" +
                "        }\n" +
                "    }\n" +
                "}\n";
        }
        else if (layout == "sidebar")
        {
            routeBlock =
                "\n#[derive(Debug, Clone, Copy, PartialEq, Eq)]\n" +
                "pub enum AppRoute {\n" +
                "    Home,\n" +
                "    Details,\n" +
                "}\n";
        }

        WriteText(Path.Combine(appDir, "src", "models", "app_model.rs"),
            "use alloc::string::String;\n\n" +
            "pub const APP_ID: &str = \"" + appId + "\";\n" +
            routeBlock + "\n" +
            "pub struct AppModel {\n" +
            "    pub counter: u32,\n" +
            "    pub status: String,\n" +
            "}\n\n" +
            "impl AppModel {\n" +
            "    pub fn new(counter: u32, ready_text: String) -> Self {\n" +
            "        Self {\n" +
            "            counter,\n" +
            "            status: ready_text,\n" +
            "        }\n" +
            "    }\n" +
            "}\n");

        // 4. layouts/
        WriteText(Path.Combine(appDir, "src", "layouts", "mod.rs"), "pub mod main_layout;\n");
        string layoutRs;
        if (layout == "csd")
        {
            layoutRs =
                "use libartan_ui::{\n" +
                "    CsdToolbarLayout, Rect, ViewTree, BUTTON_HEIGHT, BUTTON_HEIGHT_COMPACT,\n" +
                "};\n\n" +
                "use crate::id;\n\n" +
                "pub struct MainLayout;\n\n" +
                "impl MainLayout {\n" +
                "    pub fn build(tree: &mut ViewTree, width: i32, height: i32) {\n" +
                "        let shell = CsdToolbarLayout::compute(width, height, 48, 28, 14);\n" +
                "        tree.beginLayout();\n" +
                "        shell.register(tree);\n\n" +
                "        let tb_y = shell.toolbar.y + (shell.toolbar.h - BUTTON_HEIGHT_COMPACT) / 2;\n" +
                "        tree.register(id::BTN_PRIMARY, Rect::new(14, tb_y, 136, BUTTON_HEIGHT_COMPACT))\n" +
                "            .focusable()\n" +
                "            .with_tooltip(\"" + slug + ".tooltip.increment\");\n" +
                "        tree.register(id::BTN_RESET, Rect::new(158, tb_y, 112, BUTTON_HEIGHT_COMPACT))\n" +
                "            .focusable()\n" +
                "            .with_tooltip(\"" + slug + ".tooltip.reset\");\n\n" +
                "        let card_h = (shell.body.h).max(BUTTON_HEIGHT + 48);\n" +
                "        tree.register(\n" +
                "            id::CONTENT_CARD,\n" +
                "            Rect::new(shell.body.x, shell.body.y, shell.body.w, card_h),\n" +
                "        );\n" +
                "    }\n" +
                "}\n";
        }
        else if (layout == "tabs")
        {
            layoutRs =
                "use libartan_ui::{\n" +
                "    Rect, TabWorkspaceLayout, ViewTree, BUTTON_HEIGHT_COMPACT,\n" +
                "};\n\n" +
                "use crate::id;\n\n" +
                "pub struct MainLayout;\n\n" +
                "impl MainLayout {\n" +
                "    pub fn build(tree: &mut ViewTree, width: i32, height: i32) {\n" +
                "        let shell = TabWorkspaceLayout::compute(width, height, 48, 0, 28, 14);\n" +
                "        tree.beginLayout();\n" +
                "        shell.register(tree);\n\n" +
                "        let tb_y = shell.toolbar.y + (shell.toolbar.h - BUTTON_HEIGHT_COMPACT) / 2;\n" +
                "        tree.register(id::BTN_PRIMARY, Rect::new(14, tb_y, 136, BUTTON_HEIGHT_COMPACT))\n" +
                "            .focusable()\n" +
                "            .with_tooltip(\"" + slug + ".tooltip.increment\");\n" +
                "        tree.register(id::BTN_RESET, Rect::new(158, tb_y, 112, BUTTON_HEIGHT_COMPACT))\n" +
                "            .focusable()\n" +
                "            .with_tooltip(\"" + slug + ".tooltip.reset\");\n" +
                "        tree.register(id::CONTENT_CARD, shell.body);\n" +
                "    }\n" +
                "}\n";
        }
        else if (layout == "sidebar")
        {
            layoutRs =
                "use libartan_ui::{\n" +
                "    Rect, SidebarDetailLayout, ViewTree, BUTTON_HEIGHT, SIDEBAR_ITEM_HEIGHT,\n" +
                "};\n\n" +
                "use crate::id;\n\n" +
                "pub struct MainLayout;\n\n" +
                "impl MainLayout {\n" +
                "    pub fn build(tree: &mut ViewTree, width: i32, height: i32) {\n" +
                "        let shell = SidebarDetailLayout::compute(width, height, 200, 480, false, 28, 14);\n" +
                "        tree.beginLayout();\n" +
                "        shell.register(tree);\n\n" +
                "        if shell.sidebar_visible {\n" +
                "            let sx = shell.sidebar.x + 8;\n" +
                "            let sw = (shell.sidebar.w - 16).max(60);\n" +
                "            tree.register(id::NAV_HOME, Rect::new(sx, shell.sidebar.y + 10, sw, SIDEBAR_ITEM_HEIGHT))\n" +
                "                .focusable();\n" +
                "            tree.register(\n" +
                "                id::NAV_DETAILS,\n" +
                "                Rect::new(sx, shell.sidebar.y + 16 + SIDEBAR_ITEM_HEIGHT, sw, SIDEBAR_ITEM_HEIGHT),\n" +
                "            )\n" +
                "            .focusable();\n" +
                "        }\n\n" +
                "        tree.register(id::CONTENT_CARD, shell.content);\n" +
                "        let bx = shell.content.x + 18;\n" +
                "        let by = shell.content.y + 84;\n" +
                "        tree.register(id::BTN_PRIMARY, Rect::new(bx, by, 144, BUTTON_HEIGHT))\n" +
                "            .focusable()\n" +
                "            .with_tooltip(\"" + slug + ".tooltip.increment\");\n" +
                "        tree.register(id::BTN_RESET, Rect::new(bx + 154, by, 120, BUTTON_HEIGHT))\n" +
                "            .focusable()\n" +
                "            .with_tooltip(\"" + slug + ".tooltip.reset\");\n" +
                "    }\n" +
                "}\n";
        }
        else
        {
            layoutRs =
                "use libartan_ui::{\n" +
                "    Rect, SplitPane, SplitWorkspaceLayout, ViewTree, BUTTON_HEIGHT_COMPACT,\n" +
                "};\n\n" +
                "use crate::id;\n\n" +
                "pub struct MainLayout;\n\n" +
                "impl MainLayout {\n" +
                "    pub fn build(tree: &mut ViewTree, width: i32, height: i32, split: &SplitPane) {\n" +
                "        let shell = SplitWorkspaceLayout::compute(width, height, 48, 28, 14, split);\n" +
                "        tree.beginLayout();\n" +
                "        shell.register(tree);\n\n" +
                "        let tb_y = shell.toolbar.y + (shell.toolbar.h - BUTTON_HEIGHT_COMPACT) / 2;\n" +
                "        tree.register(id::BTN_PRIMARY, Rect::new(14, tb_y, 136, BUTTON_HEIGHT_COMPACT))\n" +
                "            .focusable()\n" +
                "            .with_tooltip(\"" + slug + ".tooltip.increment\");\n" +
                "        tree.register(id::BTN_RESET, Rect::new(158, tb_y, 112, BUTTON_HEIGHT_COMPACT))\n" +
                "            .focusable()\n" +
                "            .with_tooltip(\"" + slug + ".tooltip.reset\");\n" +
                "        tree.register(id::CONTENT_CARD, shell.right_pane);\n" +
                "    }\n" +
                "}\n";
        }
        WriteText(Path.Combine(appDir, "src", "layouts", "main_layout.rs"), layoutRs);

        // 5. controllers/
        WriteText(Path.Combine(appDir, "src", "controllers", "mod.rs"), "pub mod app_controller;\n");
        string ctrlExtraImports = "";
        string csdInteract =
            "        if self.csd.interact_header(win, &mut self.ui, ev, &[]) {\n" +
            "            let _ = self.ui.finish(ev);\n" +
            "            return true;\n" +
            "        }";
        string extraPointerLogic = "";
        if (layout == "tabs")
        {
            ctrlExtraImports = "use libartan_ui::CsdAction;\nuse crate::models::app_model::AppRoute;\n";
            csdInteract =
                "        match self.csd.interact_tabs(win, &mut self.ui, ev, 2, false, false) {\n" +
                "            CsdAction::TabSelected(idx) => {\n" +
                "                self.router.push(AppRoute::from_index(idx));\n" +
                "                let _ = self.ui.finish(ev);\n" +
                "                return true;\n" +
                "            }\n" +
                "            _ => {}\n" +
                "        }";
        }
        else if (layout == "sidebar")
        {
            ctrlExtraImports = "use crate::models::app_model::AppRoute;\n";
            extraPointerLogic =
                "        if self.tree.interact(&mut self.ui, id::NAV_HOME, ev) {\n" +
                "            self.router.push(AppRoute::Home);\n" +
                "            dirty = true;\n" +
                "        }\n" +
                "        if self.tree.interact(&mut self.ui, id::NAV_DETAILS, ev) {\n" +
                "            self.router.push(AppRoute::Details);\n" +
                "            dirty = true;\n" +
                "        }\n";
        }
        else if (layout == "split")
        {
            extraPointerLogic =
                "        let split_area = self.tree.rectOf(libartan_ui::slot_id::BODY);\n" +
                "        if self.split.interact(win, split_area, ev) {\n" +
                "            self.rebuild_layout();\n" +
                "            dirty = true;\n" +
                "        }\n";
        }

        WriteText(Path.Combine(appDir, "src", "controllers", "app_controller.rs"),
            "use alloc::format;\n\n" +
            "use libartan::uptime_ms;\n" +
            "use libartan_ui::{keys, shift_held, ArtanWindow, PointerEvent};\n" +
            ctrlExtraImports + "\n" +
            "use crate::app::AppState;\n" +
            "use crate::data::app_store;\n" +
            "use crate::id;\n\n" +
            "impl AppState {\n" +
            "    pub(crate) fn increment(&mut self) {\n" +
            "        self.model.counter = self.model.counter.saturating_add(1);\n" +
            "        app_store::save_counter(self.model.counter);\n" +
            "        // Demonstrates both typed `id::BTN_PRIMARY` and string `\"main.btn_primary\"` lookup:\n" +
            "        let active = self.tree.getById(id::BTN_PRIMARY).is_some()\n" +
            "            && self.tree.getById(\"main.btn_primary\").is_some();\n" +
            "        self.model.status = if active {\n" +
            "            format!(\"Counter: {}\", self.model.counter)\n" +
            "        } else {\n" +
            "            format!(\"{}\", self.model.counter)\n" +
            "        };\n" +
            "    }\n\n" +
            "    pub(crate) fn reset_counter(&mut self) {\n" +
            "        self.model.counter = 0;\n" +
            "        app_store::save_counter(0);\n" +
            "        self.model.status = self.loc.tr(\"" + slug + ".status.ready\", \"Ready\");\n" +
            "    }\n\n" +
            "    pub(crate) fn handle_pointer(&mut self, win: &mut ArtanWindow, ev: PointerEvent) -> bool {\n" +
            "        self.rebuild_layout();\n" +
            "        self.ui.begin(ev);\n\n" +
            csdInteract + "\n\n" +
            "        let mut dirty = false;\n" +
            extraPointerLogic +
            "        if self.tree.interact(&mut self.ui, id::BTN_PRIMARY, ev) {\n" +
            "            self.increment();\n" +
            "            dirty = true;\n" +
            "        }\n" +
            "        if self.tree.interact(&mut self.ui, id::BTN_RESET, ev) {\n" +
            "            self.reset_counter();\n" +
            "            dirty = true;\n" +
            "        }\n\n" +
            "        if let PointerEvent::Move { x, y } = ev {\n" +
            "            if let Some((wid, anchor, tip_key)) = self.tree.tooltipAt(x, y) {\n" +
            "                let tip = self.loc.tr(tip_key, tip_key);\n" +
            "                if self.tooltip.set_hover(wid, anchor, &tip, None, uptime_ms()) {\n" +
            "                    dirty = true;\n" +
            "                }\n" +
            "            } else if self.tooltip.clear() {\n" +
            "                dirty = true;\n" +
            "            }\n" +
            "        } else if matches!(ev, PointerEvent::Down { .. }) && self.tooltip.clear() {\n" +
            "            dirty = true;\n" +
            "        }\n\n" +
            "        self.ui.finish(ev) || dirty\n" +
            "    }\n\n" +
            "    pub(crate) fn handle_key(&mut self, ch: char) -> bool {\n" +
            "        match ch {\n" +
            "            keys::TAB => {\n" +
            "                if shift_held() {\n" +
            "                    self.tree.focusPrev();\n" +
            "                } else {\n" +
            "                    self.tree.focusNext();\n" +
            "                }\n" +
            "                true\n" +
            "            }\n" +
            "            '\\r' | '\\n' | ' ' => {\n" +
            "                if self.tree.isFocused(id::BTN_RESET) {\n" +
            "                    self.reset_counter();\n" +
            "                } else {\n" +
            "                    self.increment();\n" +
            "                }\n" +
            "                true\n" +
            "            }\n" +
            "            _ => false,\n" +
            "        }\n" +
            "    }\n" +
            "}\n");

        // 6. views/
        WriteText(Path.Combine(appDir, "src", "views", "mod.rs"), "pub mod main_view;\n");
        string viewRs;
        if (layout == "csd")
        {
            viewRs =
                "use alloc::format;\n\n" +
                "use libartan_ui::{\n" +
                "    draw_button, draw_card, draw_divider, slot_id, ButtonVariant, Canvas, Color, CsdState, Rect,\n" +
                "    Theme,\n" +
                "};\n\n" +
                "use crate::app::AppState;\n" +
                "use crate::id;\n\n" +
                "impl AppState {\n" +
                "    pub(crate) fn render_main(&mut self, canvas: &mut Canvas<'_>, theme: &Theme) {\n" +
                "        self.rebuild_layout();\n" +
                "        canvas.clear(Color::TRANSPARENT);\n\n" +
                "        let title = self.loc.tr(\"" + slug + ".title\", \"" + title + "\");\n" +
                "        let badge = format!(\"#{}\", self.model.counter);\n" +
                "        CsdState::draw_header(canvas, theme, &self.ui, &title, &badge);\n\n" +
                "        let inc_lbl = self.loc.tr(\"" + slug + ".action.increment\", \"Increment\");\n" +
                "        let rst_lbl = self.loc.tr(\"" + slug + ".action.reset\", \"Reset\");\n" +
                "        let r_inc = self.tree.rectOf(id::BTN_PRIMARY);\n" +
                "        let r_rst = self.tree.rectOf(\"main.btn_reset\");\n" +
                "        draw_button(canvas, theme, &self.ui, id::BTN_PRIMARY, r_inc, &inc_lbl, ButtonVariant::Primary, 1);\n" +
                "        draw_button(canvas, theme, &self.ui, id::BTN_RESET, r_rst, &rst_lbl, ButtonVariant::Standard, 1);\n\n" +
                "        let card = self.tree.rectOf(id::CONTENT_CARD);\n" +
                "        draw_card(canvas, theme, card, 12);\n" +
                "        canvas.draw_text_px(card.x + 18, card.y + 18, &title, theme.text_primary, 18, (card.w - 36).max(40));\n" +
                "        let desc = self.loc.tr(\"" + slug + ".description\", \"" + title + " application for Artan OS\");\n" +
                "        canvas.draw_text_px(card.x + 18, card.y + 46, &desc, theme.text_muted, 13, (card.w - 36).max(40));\n" +
                "        let stat = format!(\"Counter value: {}\", self.model.counter);\n" +
                "        canvas.draw_text_px(card.x + 18, card.y + 82, &stat, theme.accent, 16, (card.w - 36).max(40));\n\n" +
                "        let sb = self.tree.rectOf(slot_id::STATUSBAR);\n" +
                "        draw_divider(canvas, theme, 12, sb.y, (self.win_w - 24).max(16));\n" +
                "        canvas.draw_text_px(14, sb.y + 6, &self.model.status, theme.text_muted, 12, (self.win_w - 28).max(40));\n\n" +
                "        self.tooltip.draw(canvas, theme, Rect::new(0, 0, self.win_w, self.win_h));\n" +
                "    }\n" +
                "}\n";
        }
        else if (layout == "tabs")
        {
            viewRs =
                "use alloc::format;\n\n" +
                "use libartan_ui::{\n" +
                "    draw_button, draw_card, draw_divider, slot_id, ButtonVariant, Canvas, Color, CsdState, Rect,\n" +
                "    Theme,\n" +
                "};\n\n" +
                "use crate::app::AppState;\n" +
                "use crate::id;\n" +
                "use crate::models::app_model::AppRoute;\n\n" +
                "impl AppState {\n" +
                "    pub(crate) fn render_main(&mut self, canvas: &mut Canvas<'_>, theme: &Theme) {\n" +
                "        self.rebuild_layout();\n" +
                "        canvas.clear(Color::TRANSPARENT);\n\n" +
                "        let t_home = self.loc.tr(\"" + slug + ".tab.home\", \"Home\");\n" +
                "        let t_details = self.loc.tr(\"" + slug + ".tab.details\", \"Details\");\n" +
                "        let tabs = [t_home.as_str(), t_details.as_str()];\n" +
                "        CsdState::draw_tabs(canvas, theme, &self.ui, &tabs, self.router.current().index(), false, false);\n\n" +
                "        let inc_lbl = self.loc.tr(\"" + slug + ".action.increment\", \"Increment\");\n" +
                "        let rst_lbl = self.loc.tr(\"" + slug + ".action.reset\", \"Reset\");\n" +
                "        draw_button(canvas, theme, &self.ui, id::BTN_PRIMARY, self.tree.rectOf(id::BTN_PRIMARY), &inc_lbl, ButtonVariant::Primary, 1);\n" +
                "        draw_button(canvas, theme, &self.ui, id::BTN_RESET, self.tree.rectOf(\"main.btn_reset\"), &rst_lbl, ButtonVariant::Standard, 1);\n\n" +
                "        let card = self.tree.rectOf(id::CONTENT_CARD);\n" +
                "        draw_card(canvas, theme, card, 12);\n" +
                "        match self.router.current() {\n" +
                "            AppRoute::Home => {\n" +
                "                let title = self.loc.tr(\"" + slug + ".title\", \"" + title + "\");\n" +
                "                canvas.draw_text_px(card.x + 18, card.y + 18, &title, theme.text_primary, 18, (card.w - 36).max(40));\n" +
                "                let stat = format!(\"Counter: {}\", self.model.counter);\n" +
                "                canvas.draw_text_px(card.x + 18, card.y + 52, &stat, theme.accent, 16, (card.w - 36).max(40));\n" +
                "            }\n" +
                "            AppRoute::Details => {\n" +
                "                let desc = self.loc.tr(\"" + slug + ".description\", \"" + title + " application for Artan OS\");\n" +
                "                canvas.draw_text_px(card.x + 18, card.y + 18, &t_details, theme.text_primary, 18, (card.w - 36).max(40));\n" +
                "                canvas.draw_text_px(card.x + 18, card.y + 50, &desc, theme.text_muted, 13, (card.w - 36).max(40));\n" +
                "            }\n" +
                "        }\n\n" +
                "        let sb = self.tree.rectOf(slot_id::STATUSBAR);\n" +
                "        draw_divider(canvas, theme, 12, sb.y, (self.win_w - 24).max(16));\n" +
                "        canvas.draw_text_px(14, sb.y + 6, &self.model.status, theme.text_muted, 12, (self.win_w - 28).max(40));\n\n" +
                "        self.tooltip.draw(canvas, theme, Rect::new(0, 0, self.win_w, self.win_h));\n" +
                "    }\n" +
                "}\n";
        }
        else if (layout == "sidebar")
        {
            viewRs =
                "use alloc::format;\n\n" +
                "use libartan_ui::{\n" +
                "    draw_button, draw_card, draw_divider, draw_sidebar_item, draw_sidebar_panel, slot_id,\n" +
                "    ButtonVariant, Canvas, Color, CsdState, IconId, Rect, Theme,\n" +
                "};\n\n" +
                "use crate::app::AppState;\n" +
                "use crate::id;\n" +
                "use crate::models::app_model::AppRoute;\n\n" +
                "impl AppState {\n" +
                "    pub(crate) fn render_main(&mut self, canvas: &mut Canvas<'_>, theme: &Theme) {\n" +
                "        self.rebuild_layout();\n" +
                "        canvas.clear(Color::TRANSPARENT);\n\n" +
                "        let title = self.loc.tr(\"" + slug + ".title\", \"" + title + "\");\n" +
                "        let badge = format!(\"#{}\", self.model.counter);\n" +
                "        CsdState::draw_header(canvas, theme, &self.ui, &title, &badge);\n\n" +
                "        let sb_panel = self.tree.rectOf(slot_id::SIDEBAR);\n" +
                "        if sb_panel.w > 0 {\n" +
                "            draw_sidebar_panel(canvas, theme, sb_panel);\n" +
                "            let t_home = self.loc.tr(\"" + slug + ".tab.home\", \"Home\");\n" +
                "            let t_details = self.loc.tr(\"" + slug + ".tab.details\", \"Details\");\n" +
                "            let cur = self.router.current();\n" +
                "            draw_sidebar_item(canvas, theme, &self.ui, id::NAV_HOME, self.tree.rectOf(id::NAV_HOME), &t_home, IconId::Home, cur == AppRoute::Home);\n" +
                "            draw_sidebar_item(canvas, theme, &self.ui, id::NAV_DETAILS, self.tree.rectOf(id::NAV_DETAILS), &t_details, IconId::Info, cur == AppRoute::Details);\n" +
                "        }\n\n" +
                "        let card = self.tree.rectOf(id::CONTENT_CARD);\n" +
                "        draw_card(canvas, theme, card, 12);\n" +
                "        let heading = match self.router.current() {\n" +
                "            AppRoute::Home => self.loc.tr(\"" + slug + ".tab.home\", \"Home\"),\n" +
                "            AppRoute::Details => self.loc.tr(\"" + slug + ".tab.details\", \"Details\"),\n" +
                "        };\n" +
                "        canvas.draw_text_px(card.x + 18, card.y + 18, &heading, theme.text_primary, 18, (card.w - 36).max(40));\n" +
                "        let stat = format!(\"Counter: {}\", self.model.counter);\n" +
                "        canvas.draw_text_px(card.x + 18, card.y + 48, &stat, theme.accent, 15, (card.w - 36).max(40));\n\n" +
                "        let inc_lbl = self.loc.tr(\"" + slug + ".action.increment\", \"Increment\");\n" +
                "        let rst_lbl = self.loc.tr(\"" + slug + ".action.reset\", \"Reset\");\n" +
                "        draw_button(canvas, theme, &self.ui, id::BTN_PRIMARY, self.tree.rectOf(id::BTN_PRIMARY), &inc_lbl, ButtonVariant::Primary, 1);\n" +
                "        draw_button(canvas, theme, &self.ui, id::BTN_RESET, self.tree.rectOf(\"main.btn_reset\"), &rst_lbl, ButtonVariant::Standard, 1);\n\n" +
                "        let st = self.tree.rectOf(slot_id::STATUSBAR);\n" +
                "        draw_divider(canvas, theme, 12, st.y, (self.win_w - 24).max(16));\n" +
                "        canvas.draw_text_px(14, st.y + 6, &self.model.status, theme.text_muted, 12, (self.win_w - 28).max(40));\n\n" +
                "        self.tooltip.draw(canvas, theme, Rect::new(0, 0, self.win_w, self.win_h));\n" +
                "    }\n" +
                "}\n";
        }
        else
        {
            viewRs =
                "use alloc::format;\n\n" +
                "use libartan_ui::{\n" +
                "    draw_button, draw_card, draw_divider, slot_id, ButtonVariant, Canvas, Color, CsdState, Rect,\n" +
                "    Theme,\n" +
                "};\n\n" +
                "use crate::app::AppState;\n" +
                "use crate::id;\n\n" +
                "impl AppState {\n" +
                "    pub(crate) fn render_main(&mut self, canvas: &mut Canvas<'_>, theme: &Theme) {\n" +
                "        self.rebuild_layout();\n" +
                "        canvas.clear(Color::TRANSPARENT);\n\n" +
                "        let title = self.loc.tr(\"" + slug + ".title\", \"" + title + "\");\n" +
                "        let badge = format!(\"#{}\", self.model.counter);\n" +
                "        CsdState::draw_header(canvas, theme, &self.ui, &title, &badge);\n\n" +
                "        let inc_lbl = self.loc.tr(\"" + slug + ".action.increment\", \"Increment\");\n" +
                "        let rst_lbl = self.loc.tr(\"" + slug + ".action.reset\", \"Reset\");\n" +
                "        draw_button(canvas, theme, &self.ui, id::BTN_PRIMARY, self.tree.rectOf(id::BTN_PRIMARY), &inc_lbl, ButtonVariant::Primary, 1);\n" +
                "        draw_button(canvas, theme, &self.ui, id::BTN_RESET, self.tree.rectOf(\"main.btn_reset\"), &rst_lbl, ButtonVariant::Standard, 1);\n\n" +
                "        let left = self.tree.rectOf(slot_id::LEFT_PANE);\n" +
                "        let right = self.tree.rectOf(id::CONTENT_CARD);\n" +
                "        let body = self.tree.rectOf(slot_id::BODY);\n" +
                "        draw_card(canvas, theme, left, 10);\n" +
                "        draw_card(canvas, theme, right, 10);\n" +
                "        self.split.draw(canvas, theme, body);\n\n" +
                "        let t_home = self.loc.tr(\"" + slug + ".tab.home\", \"Home\");\n" +
                "        let t_details = self.loc.tr(\"" + slug + ".tab.details\", \"Details\");\n" +
                "        canvas.draw_text_px(left.x + 14, left.y + 14, &t_home, theme.text_primary, 16, (left.w - 28).max(40));\n" +
                "        let stat = format!(\"Counter: {}\", self.model.counter);\n" +
                "        canvas.draw_text_px(left.x + 14, left.y + 44, &stat, theme.accent, 14, (left.w - 28).max(40));\n\n" +
                "        canvas.draw_text_px(right.x + 14, right.y + 14, &t_details, theme.text_primary, 16, (right.w - 28).max(40));\n" +
                "        let desc = self.loc.tr(\"" + slug + ".description\", \"" + title + " application for Artan OS\");\n" +
                "        canvas.draw_text_px(right.x + 14, right.y + 44, &desc, theme.text_muted, 13, (right.w - 28).max(40));\n\n" +
                "        let sb = self.tree.rectOf(slot_id::STATUSBAR);\n" +
                "        draw_divider(canvas, theme, 12, sb.y, (self.win_w - 24).max(16));\n" +
                "        canvas.draw_text_px(14, sb.y + 6, &self.model.status, theme.text_muted, 12, (self.win_w - 28).max(40));\n\n" +
                "        self.tooltip.draw(canvas, theme, Rect::new(0, 0, self.win_w, self.win_h));\n" +
                "    }\n" +
                "}\n";
        }
        WriteText(Path.Combine(appDir, "src", "views", "main_view.rs"), viewRs);

        // 7. app.rs
        string extraUiImp = "";
        string extraModelImp = "";
        string extraField = "";
        string extraInit = "";
        string rebuildCall = "MainLayout::build(&mut self.tree, self.win_w, self.win_h);";
        if (layout == "tabs" || layout == "sidebar")
        {
            extraUiImp = "AppRouter, ";
            extraModelImp = ", AppRoute";
            extraField = "    pub(crate) router: AppRouter<AppRoute>,\n";
            extraInit = "            router: AppRouter::new(AppRoute::Home),\n";
        }
        else if (layout == "split")
        {
            extraUiImp = "SplitOrientation, SplitPane, ";
            extraField = "    pub(crate) split: SplitPane,\n";
            extraInit = "            split: SplitPane::new(SplitOrientation::Horizontal, 380).with_min_sizes(160, 220),\n";
            rebuildCall = "MainLayout::build(&mut self.tree, self.win_w, self.win_h, &self.split);";
        }

        WriteText(Path.Combine(appDir, "src", "app.rs"),
            "use libartan::locale::LocaleCatalog;\n" +
            "use libartan_ui::{\n" +
            "    " + extraUiImp + "AppHandler, ArtanApp, ArtanWindow, Canvas, CsdState, PointerEvent, Theme, Tooltip,\n" +
            "    UiState, ViewTree, WindowConfig,\n" +
            "};\n\n" +
            "use crate::data::app_store;\n" +
            "use crate::layouts::main_layout::MainLayout;\n" +
            "use crate::models::app_model::{AppModel, APP_ID" + extraModelImp + "};\n\n" +
            "pub(crate) struct AppState {\n" +
            "    pub(crate) loc: LocaleCatalog,\n" +
            "    pub(crate) ui: UiState,\n" +
            "    pub(crate) csd: CsdState,\n" +
            "    pub(crate) tooltip: Tooltip,\n" +
            "    pub(crate) tree: ViewTree,\n" +
            extraField +
            "    pub(crate) model: AppModel,\n" +
            "    pub(crate) win_w: i32,\n" +
            "    pub(crate) win_h: i32,\n" +
            "}\n\n" +
            "impl AppState {\n" +
            "    fn new() -> Self {\n" +
            "        let loc = LocaleCatalog::for_current_app(APP_ID);\n" +
            "        let ready = loc.tr(\"" + slug + ".status.ready\", \"Ready\");\n" +
            "        let counter = app_store::load_counter();\n" +
            "        Self {\n" +
            "            loc,\n" +
            "            ui: UiState::new(),\n" +
            "            csd: CsdState::new(),\n" +
            "            tooltip: Tooltip::new(),\n" +
            "            tree: ViewTree::new(),\n" +
            extraInit +
            "            model: AppModel::new(counter, ready),\n" +
            "            win_w: 680,\n" +
            "            win_h: 460,\n" +
            "        }\n" +
            "    }\n\n" +
            "    pub(crate) fn rebuild_layout(&mut self) {\n" +
            "        " + rebuildCall + "\n" +
            "    }\n" +
            "}\n\n" +
            "impl AppHandler for AppState {\n" +
            "    fn onCreate(&mut self, win: &mut ArtanWindow) {\n" +
            "        let title = self.loc.tr(\"" + slug + ".title\", \"" + title + "\");\n" +
            "        win.setTitle(&title);\n" +
            "        self.rebuild_layout();\n" +
            "    }\n\n" +
            "    fn onResize(&mut self, _win: &mut ArtanWindow, width: i32, height: i32) {\n" +
            "        self.win_w = width.max(360);\n" +
            "        self.win_h = height.max(260);\n" +
            "        self.rebuild_layout();\n" +
            "    }\n\n" +
            "    fn onLanguageChanged(&mut self, win: &mut ArtanWindow) {\n" +
            "        self.loc = LocaleCatalog::for_current_app(APP_ID);\n" +
            "        let title = self.loc.tr(\"" + slug + ".title\", \"" + title + "\");\n" +
            "        win.setTitle(&title);\n" +
            "    }\n\n" +
            "    fn onTick(&mut self, _win: &mut ArtanWindow, now_ms: u64) -> bool {\n" +
            "        self.tooltip.update(now_ms)\n" +
            "    }\n\n" +
            "    fn onMouseMove(&mut self, win: &mut ArtanWindow, x: i32, y: i32, _left_held: bool) -> bool {\n" +
            "        self.handle_pointer(win, PointerEvent::Move { x, y })\n" +
            "    }\n\n" +
            "    fn onMouseDown(&mut self, win: &mut ArtanWindow, x: i32, y: i32, button: u8) -> bool {\n" +
            "        self.handle_pointer(win, PointerEvent::Down { x, y, button })\n" +
            "    }\n\n" +
            "    fn onMouseUp(&mut self, win: &mut ArtanWindow, x: i32, y: i32, button: u8) -> bool {\n" +
            "        self.handle_pointer(win, PointerEvent::Up { x, y, button })\n" +
            "    }\n\n" +
            "    fn onKey(&mut self, _win: &mut ArtanWindow, ch: char) -> bool {\n" +
            "        self.handle_key(ch)\n" +
            "    }\n\n" +
            "    fn onRender(&mut self, canvas: &mut Canvas<'_>, theme: &Theme) {\n" +
            "        self.render_main(canvas, theme);\n" +
            "    }\n\n" +
            "    fn onSaveState(&mut self) {\n" +
            "        app_store::save_counter(self.model.counter);\n" +
            "    }\n" +
            "}\n\n" +
            "pub fn run(_args: &str) -> i32 {\n" +
            "    let loc = LocaleCatalog::for_current_app(APP_ID);\n" +
            "    let title = loc.tr(\"" + slug + ".title\", \"" + title + "\");\n" +
            "    ArtanApp::run_csd(\n" +
            "        WindowConfig {\n" +
            "            app_id: APP_ID,\n" +
            "            title: &title,\n" +
            "            width: 680,\n" +
            "            height: 460,\n" +
            "            min_width: 420,\n" +
            "            min_height: 300,\n" +
            "        },\n" +
            "        AppState::new(),\n" +
            "    )\n" +
            "}\n");
    }
}
