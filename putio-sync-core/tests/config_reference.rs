//! The config reference page of the docs (feature 065) is generated from the code:
//! `site/book/src/config-reference.md` lists every setting `config.toml` takes, with its
//! type, default, environment variable and whether a change applies while the daemon
//! runs. This test fails when the page is out of date.
//!
//! Regenerate after changing a config struct: `make config-reference`
//! (`UPDATE_CONFIG_REFERENCE=1 cargo test -p putio-sync-core --test config_reference`).
//!
//! Where each column comes from:
//! - keys, types and descriptions: the config structs' fields and their doc comments,
//!   read from this crate's sources with `syn`, starting at `Config`
//! - defaults: `Config::default()` (and each section's `Default`) as TOML
//! - applies: `putio_sync_core::restart::needs_restart`
//! - environment variables: [`ENV`] below, which a test checks against every
//!   `PUTIO_SYNC_*` name in the workspace's sources

use putio_sync_core::config::Config;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use syn::{Attribute, Expr, Fields, GenericArgument, Item, Lit, Meta, PathArguments, Type};

const PAGE: &str = "site/book/src/config-reference.md";

/// Environment variables that override a setting: `(key, variable, note)`
const ENV: &[(&str, &str, &str)] = &[
    ("api.auth_token", "PUTIO_SYNC_API_TOKEN", ""),
    ("api.bind", "PUTIO_SYNC_API_BIND", "comma-separated list"),
    ("api.listen", "PUTIO_SYNC_API_LISTEN", ""),
    ("arr.password", "PUTIO_SYNC_ARR_PASSWORD", ""),
    (
        "arr.servers[].api_key",
        "PUTIO_SYNC_RADARR_API_KEY",
        "the first Radarr server",
    ),
    (
        "arr.servers[].api_key",
        "PUTIO_SYNC_SONARR_API_KEY",
        "the first Sonarr server",
    ),
    ("dlna.enabled", "PUTIO_SYNC_DLNA_ENABLED", ""),
    ("dlna.name", "PUTIO_SYNC_DLNA_NAME", ""),
    ("dlna.port", "PUTIO_SYNC_DLNA_PORT", ""),
    ("logging.console_format", "PUTIO_SYNC_LOG_FORMAT", ""),
    ("metrics.enabled", "PUTIO_SYNC_METRICS_ENABLED", ""),
    ("metrics.bind", "PUTIO_SYNC_METRICS_BIND", ""),
    ("metrics.path", "PUTIO_SYNC_METRICS_PATH", ""),
    ("metrics.detail", "PUTIO_SYNC_METRICS_DETAIL", ""),
    ("precheck.enabled", "PUTIO_SYNC_PRECHECK_ENABLED", ""),
    (
        "precheck.magnet_lookup",
        "PUTIO_SYNC_PRECHECK_MAGNET_LOOKUP",
        "",
    ),
    ("putio.app_id", "PUTIO_SYNC_APP_ID", ""),
    (
        "subtitles.opensubtitles.api_key",
        "PUTIO_SYNC_OPENSUBTITLES_API_KEY",
        "",
    ),
    (
        "subtitles.opensubtitles.password",
        "PUTIO_SYNC_OPENSUBTITLES_PASSWORD",
        "",
    ),
    (
        "subtitles.transcription.api_key",
        "PUTIO_SYNC_TRANSCRIPTION_API_KEY",
        "",
    ),
    ("search.api_key", "PUTIO_SYNC_SEARCH_API_KEY", ""),
    ("tailscale.socket", "PUTIO_SYNC_TAILSCALE_SOCKET", ""),
    (
        "translation.chat.api_key",
        "PUTIO_SYNC_TRANSLATION_API_KEY",
        "",
    ),
    ("ui.language", "PUTIO_SYNC_LANG", "for one process"),
    (
        "usage_stats.enabled",
        "PUTIO_SYNC_USAGE_STATS",
        "`1` or `0`; wins over the file",
    ),
];

/// Variables that are read but set no key of `config.toml`: `(variable, what it does)`
const OTHER_ENV: &[(&str, &str)] = &[
    (
        "RUST_LOG",
        "Log level (`error`, `warn`, `info`, `debug`, `trace`) or a filter. While it is set it \
         replaces `[logging] level` and `module_filters`.",
    ),
    (
        "PUTIO_SYNC_CONFIG",
        "Path of the config file, in place of `~/.putiosync/config.toml`.",
    ),
    (
        "PUTIO_SYNC_PUTIO_TOKEN",
        "Put.io token for `putio-sync setup`, in place of the device link or standard input.",
    ),
    (
        "PUTIO_SYNC_ALLOW_LOCAL_FETCH",
        "Lets fetches kept to public addresses (plugin installs, the release check, usage \
         stats) reach local ones. Cloud metadata addresses stay refused.",
    ),
    (
        "PUTIO_SYNC_ARCHIVE_DIR",
        "`putio-sync archive`: the archive folder (same as its flag).",
    ),
    (
        "PUTIO_SYNC_ARCHIVE_INSTANCE",
        "`putio-sync archive`: the instance name (same as its flag).",
    ),
    (
        "PUTIO_SYNC_ARCHIVE_KEEP_DAYS",
        "`putio-sync archive`: days of archives to keep (same as its flag).",
    ),
    (
        "PUTIO_SYNC_ARCHIVE_PROMETHEUS_URL",
        "`putio-sync archive metrics`: the Prometheus address (same as its flag).",
    ),
    (
        "PUTIO_SYNC_INSTALL",
        "Names the install channel for the update check, in place of detecting it.",
    ),
    (
        "PUTIO_SYNC_IMAGE",
        "Set in the container image: the image name the update check reports.",
    ),
    (
        "PUTIO_SYNC_IMAGE_VARIANT",
        "Set in the container image: the image variant the update check reports.",
    ),
];

/// `PUTIO_SYNC_*` names in the sources that are not inputs a user sets: build-time
/// values, debug-build and test switches, what hooks and pipeline commands receive, and
/// prefixes that doc comments mention
const NOT_INPUTS: &[&str] = &[
    "PUTIO_SYNC_BUILTIN_APP_ID",
    "PUTIO_SYNC_GIT_SHA",
    "PUTIO_SYNC_UPDATE_API",
    "PUTIO_SYNC_REAL_DEBRID_URL",
    "PUTIO_SYNC_UPDATE_PUBKEY",
    "PUTIO_SYNC_TEST_FAIL_START",
    "PUTIO_SYNC_HOOK_NAME",
    "PUTIO_SYNC_EVENT_ID",
    "PUTIO_SYNC_EVENT_TYPE",
    "PUTIO_SYNC_ITEM_CATEGORY",
    "PUTIO_SYNC_ITEM_DIR",
    "PUTIO_SYNC_ITEM_JSON",
    "PUTIO_SYNC_ITEM_KEY",
    "PUTIO_SYNC_ITEM_NAME",
    "PUTIO_SYNC_ITEM_SOURCE",
    "PUTIO_SYNC_ITEM_STAGE",
    "PUTIO_SYNC_",
    "PUTIO_SYNC_API_",
    "PUTIO_SYNC_METRICS_",
    "PUTIO_SYNC_EVENT_",
    "PUTIO_SYNC_ITEM_",
];

fn repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let mut entries: Vec<PathBuf> = std::fs::read_dir(dir)
        .unwrap_or_else(|e| panic!("read {}: {e}", dir.display()))
        .map(|e| e.unwrap().path())
        .collect();
    entries.sort();
    for path in entries {
        if path.is_dir() {
            rust_files(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

/// What serde does with a struct, enum, field or variant
#[derive(Default, Clone)]
struct Serde {
    rename: Option<String>,
    rename_all: Option<String>,
    default: bool,
    default_fn: bool,
    skip: bool,
    flatten: bool,
    untagged: bool,
    tag: Option<String>,
}

fn serde_of(attrs: &[Attribute]) -> Serde {
    let mut out = Serde::default();
    for attr in attrs.iter().filter(|a| a.path().is_ident("serde")) {
        let _ = attr.parse_nested_meta(|meta| {
            let name = meta.path.get_ident().map(|i| i.to_string());
            let text = |meta: &syn::meta::ParseNestedMeta| -> Option<String> {
                let value = meta.value().ok()?;
                match value.parse::<Lit>().ok()? {
                    Lit::Str(s) => Some(s.value()),
                    _ => None,
                }
            };
            match name.as_deref() {
                Some("rename") => out.rename = text(&meta),
                Some("rename_all") => out.rename_all = text(&meta),
                Some("tag") => out.tag = text(&meta),
                Some("default") => {
                    if text(&meta).is_some() {
                        out.default_fn = true;
                    }
                    out.default = true;
                }
                Some("skip") | Some("skip_deserializing") => out.skip = true,
                Some("flatten") => out.flatten = true,
                Some("untagged") => out.untagged = true,
                _ => {
                    // alias, skip_serializing_if, serialize_with, content, ...: eat a value
                    let _ = text(&meta);
                }
            }
            Ok(())
        });
    }
    out
}

/// A doc comment as one line: its first paragraph
fn doc_of(attrs: &[Attribute]) -> String {
    let mut lines = Vec::new();
    for attr in attrs.iter().filter(|a| a.path().is_ident("doc")) {
        if let Meta::NameValue(nv) = &attr.meta {
            if let Expr::Lit(lit) = &nv.value {
                if let Lit::Str(s) = &lit.lit {
                    lines.push(s.value());
                }
            }
        }
    }
    let mut out = String::new();
    for line in lines {
        let line = line.trim();
        if line.is_empty() || line.starts_with("```") || line.starts_with('#') {
            if out.is_empty() {
                continue;
            }
            break;
        }
        if line.starts_with("- ") && !out.is_empty() {
            break;
        }
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(line);
    }
    out
}

fn rename(name: &str, rule: Option<&str>) -> String {
    let words: Vec<String> = {
        // PascalCase or snake_case into lower-case words
        let mut words = Vec::new();
        let mut word = String::new();
        for c in name.chars() {
            if c == '_' {
                if !word.is_empty() {
                    words.push(std::mem::take(&mut word));
                }
            } else if c.is_uppercase() && !word.is_empty() {
                words.push(std::mem::take(&mut word));
                word.extend(c.to_lowercase());
            } else {
                word.extend(c.to_lowercase());
            }
        }
        if !word.is_empty() {
            words.push(word);
        }
        words
    };
    match rule {
        None => name.to_string(),
        Some("lowercase") => words.concat(),
        Some("snake_case") => words.join("_"),
        Some("kebab-case") => words.join("-"),
        Some("UPPERCASE") => words.concat().to_uppercase(),
        Some("PascalCase") => words.iter().map(|w| capital(w)).collect(),
        Some("camelCase") => words
            .iter()
            .enumerate()
            .map(|(i, w)| if i == 0 { w.clone() } else { capital(w) })
            .collect(),
        Some("SCREAMING_SNAKE_CASE") => words.join("_").to_uppercase(),
        Some(other) => panic!("rename_all = {other:?} is not handled"),
    }
}

fn capital(word: &str) -> String {
    let mut chars = word.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

struct Struct {
    doc: String,
    serde: Serde,
    fields: Vec<Field>,
}

struct Field {
    name: String,
    doc: String,
    serde: Serde,
    ty: Type,
}

struct Enum {
    /// The values a unit-only enum takes in TOML; empty when a variant holds data
    values: Vec<String>,
}

/// The crate's structs and enums by name. A name can be defined in more than one file
/// (`Kind`), so each definition keeps its file and a lookup prefers the file it is
/// asked from.
#[derive(Default)]
struct Sources {
    structs: BTreeMap<String, Vec<(PathBuf, Struct)>>,
    enums: BTreeMap<String, Vec<(PathBuf, Enum)>>,
}

fn pick<'a, T>(
    all: Option<&'a Vec<(PathBuf, T)>>,
    name: &str,
    from: &Path,
) -> Option<&'a (PathBuf, T)> {
    let all = all?;
    if let Some(here) = all.iter().find(|(file, _)| file == from) {
        return Some(here);
    }
    assert!(
        all.len() == 1,
        "{name} is defined in {} files and none is {}",
        all.len(),
        from.display()
    );
    all.first()
}

impl Sources {
    fn strukt(&self, name: &str, from: &Path) -> Option<&(PathBuf, Struct)> {
        pick(self.structs.get(name), name, from)
    }

    fn enumm(&self, name: &str, from: &Path) -> Option<&(PathBuf, Enum)> {
        pick(self.enums.get(name), name, from)
    }
}

fn collect(items: &[Item], file: &Path, out: &mut Sources) {
    for item in items {
        match item {
            Item::Mod(m) => {
                // `mod tests` holds fixtures, not config
                let test = m.attrs.iter().any(|a| a.path().is_ident("cfg"));
                if let (Some((_, items)), false) = (&m.content, test) {
                    collect(items, file, out);
                }
            }
            Item::Struct(s) => {
                let Fields::Named(named) = &s.fields else {
                    continue;
                };
                let serde = serde_of(&s.attrs);
                let fields = named
                    .named
                    .iter()
                    .map(|f| {
                        let fs = serde_of(&f.attrs);
                        let ident = f.ident.as_ref().unwrap().to_string();
                        let ident = ident.trim_start_matches("r#");
                        Field {
                            name: fs
                                .rename
                                .clone()
                                .unwrap_or_else(|| rename(ident, serde.rename_all.as_deref())),
                            doc: doc_of(&f.attrs),
                            serde: fs,
                            ty: f.ty.clone(),
                        }
                    })
                    .collect();
                out.structs.entry(s.ident.to_string()).or_default().push((
                    file.to_path_buf(),
                    Struct {
                        doc: doc_of(&s.attrs),
                        serde,
                        fields,
                    },
                ));
            }
            Item::Enum(e) => {
                let serde = serde_of(&e.attrs);
                let unit = e.variants.iter().all(|v| matches!(v.fields, Fields::Unit));
                let values = if unit && !serde.untagged && serde.tag.is_none() {
                    e.variants
                        .iter()
                        .filter(|v| !serde_of(&v.attrs).skip)
                        .map(|v| {
                            serde_of(&v.attrs).rename.unwrap_or_else(|| {
                                rename(&v.ident.to_string(), serde.rename_all.as_deref())
                            })
                        })
                        .collect()
                } else {
                    Vec::new()
                };
                out.enums
                    .entry(e.ident.to_string())
                    .or_default()
                    .push((file.to_path_buf(), Enum { values }));
            }
            _ => {}
        }
    }
}

fn sources() -> Sources {
    let mut files = Vec::new();
    rust_files(
        &PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src"),
        &mut files,
    );
    let mut out = Sources::default();
    for path in files {
        let text = std::fs::read_to_string(&path).unwrap();
        let file =
            syn::parse_file(&text).unwrap_or_else(|e| panic!("parse {}: {e}", path.display()));
        collect(&file.items, &path, &mut out);
    }
    out
}

/// `Option<T>` -> ("Option", [T]); `PathBuf` -> ("PathBuf", [])
fn shape(ty: &Type) -> (String, Vec<&Type>) {
    let Type::Path(p) = ty else {
        return ("?".to_string(), Vec::new());
    };
    let last = p.path.segments.last().unwrap();
    let args = match &last.arguments {
        PathArguments::AngleBracketed(a) => a
            .args
            .iter()
            .filter_map(|a| match a {
                GenericArgument::Type(t) => Some(t),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    };
    (last.ident.to_string(), args)
}

/// One row of the page
#[derive(Debug, Clone, PartialEq)]
struct Row {
    /// `download.windows[].days`
    key: String,
    ty: String,
    /// The field can be left out because it is an `Option`, a list or a map
    empty: Option<&'static str>,
    /// The field has no serde default: a table that has it must set it
    required: bool,
    doc: String,
}

/// A table of the page: `[download]`, `[[download.windows]]`, `[plugins.<name>]`
struct Section {
    /// `download.windows[]`
    path: String,
    doc: String,
    rows: Vec<Row>,
}

struct Walk<'a> {
    src: &'a Sources,
    sections: Vec<Section>,
    /// Field types that are neither a known struct nor a type [`leaf`] names
    unknown: BTreeSet<String>,
    stack: Vec<String>,
    /// The file of the struct being walked: where its fields' types are looked up from
    file: PathBuf,
}

impl Walk<'_> {
    fn leaf(&mut self, ty: &Type) -> Option<String> {
        let (name, args) = shape(ty);
        Some(match name.as_str() {
            "String" | "str" => "string".to_string(),
            "bool" => "true or false".to_string(),
            "u8" | "u16" | "u32" | "u64" | "usize" | "i8" | "i16" | "i32" | "i64" | "isize" => {
                "whole number".to_string()
            }
            "f32" | "f64" => "number".to_string(),
            "PathBuf" => "path".to_string(),
            "Value" => "any TOML value".to_string(),
            "Table" => "table".to_string(),
            "Vec" | "BTreeSet" | "HashSet" => {
                let inner = self.leaf(args.first()?)?;
                format!("list of {}", plural(&inner))
            }
            "BTreeMap" | "HashMap" => {
                let inner = self.leaf(args.get(1)?)?;
                format!("table of {}", plural(&inner))
            }
            "Option" => self.leaf(args.first()?)?,
            other => {
                if let Some((_, e)) = self.src.enumm(other, &self.file) {
                    if e.values.is_empty() {
                        LEAF_TYPES
                            .iter()
                            .find(|(n, _)| *n == other)
                            .map(|(_, text)| text.to_string())
                            .or_else(|| {
                                self.unknown.insert(other.to_string());
                                None
                            })?
                    } else {
                        let values: Vec<String> =
                            e.values.iter().map(|v| format!("`\"{v}\"`")).collect();
                        format!("one of {}", values.join(", "))
                    }
                } else if let Some((_, text)) = LEAF_TYPES.iter().find(|(n, _)| *n == other) {
                    text.to_string()
                } else {
                    return None;
                }
            }
        })
    }

    /// The struct a field's type holds, and how: "", "[]" (list) or ".<name>" (map)
    fn table_of(&self, ty: &Type) -> Option<(String, &'static str, bool)> {
        let (name, args) = shape(ty);
        match name.as_str() {
            "Option" => self
                .table_of(args.first()?)
                .map(|(n, how, _)| (n, how, true)),
            "Vec" => {
                let (inner, _) = shape(args.first()?);
                self.src
                    .strukt(&inner, &self.file)
                    .is_some()
                    .then_some((inner, "[]", true))
            }
            "BTreeMap" | "HashMap" => {
                let (inner, _) = shape(args.get(1)?);
                self.src
                    .strukt(&inner, &self.file)
                    .is_some()
                    .then_some((inner, ".<name>", true))
            }
            _ => self
                .src
                .strukt(&name, &self.file)
                .is_some()
                .then_some((name, "", false)),
        }
    }

    fn walk(&mut self, name: &str, path: &str, doc: &str) {
        assert!(
            !self.stack.iter().any(|s| s == name),
            "{name} holds itself at {path}"
        );
        self.stack.push(name.to_string());
        let index = self.sections.len();
        self.sections.push(Section {
            path: path.to_string(),
            doc: doc.to_string(),
            rows: Vec::new(),
        });
        let outer = self.file.clone();
        self.fields(name, path, index);
        self.file = outer;
        self.stack.pop();
    }

    fn fields(&mut self, name: &str, path: &str, index: usize) {
        let src = self.src;
        let (file, s) = src
            .strukt(name, &self.file)
            .unwrap_or_else(|| panic!("no struct {name}"));
        for f in &s.fields {
            self.file = file.clone();
            if f.serde.skip {
                continue;
            }
            if f.serde.flatten {
                let (inner, _) = shape(&f.ty);
                self.fields(&inner, path, index);
                continue;
            }
            let key = if path.is_empty() {
                f.name.clone()
            } else {
                format!("{path}.{}", f.name)
            };
            if let Some((inner, how, _)) = self.table_of(&f.ty) {
                let doc = if f.doc.is_empty() {
                    src.strukt(&inner, file)
                        .map(|(_, s)| s.doc.clone())
                        .unwrap_or_default()
                } else {
                    f.doc.clone()
                };
                self.walk(&inner, &format!("{key}{how}"), &doc);
                continue;
            }
            let (outer, _) = shape(&f.ty);
            let empty = match outer.as_str() {
                "Option" => Some("unset"),
                "Vec" | "BTreeSet" | "HashSet" => Some("`[]`"),
                "BTreeMap" | "HashMap" => Some("`{}`"),
                _ => None,
            };
            let Some(ty) = self.leaf(&f.ty) else {
                let (n, args) = shape(&f.ty);
                let inner = args.last().map(|t| shape(t).0).unwrap_or_default();
                self.unknown.insert(format!("{key}: {n}<{inner}>"));
                continue;
            };
            self.sections[index].rows.push(Row {
                key,
                ty,
                empty,
                required: !(f.serde.default || s.serde.default || empty == Some("unset")),
                doc: f.doc.clone(),
            });
        }
    }
}

fn plural(ty: &str) -> String {
    match ty {
        "string" => "strings".to_string(),
        "path" => "paths".to_string(),
        "whole number" => "whole numbers".to_string(),
        "number" => "numbers".to_string(),
        other => format!("values ({other})"),
    }
}

/// Types written as one TOML value by their own `Serialize`/`Deserialize`, or enums
/// whose variants hold data: `(type, how it is written)`
const LEAF_TYPES: &[(&str, &str)] = &[
    ("BindList", "string or list of strings"),
    ("Existing", "`\"ignore\"` or `\"download\"`"),
    ("Flag", "true or false, or the same as a string"),
    ("Limit", "`\"unlimited\"`, `\"paused\"` or bytes per second"),
];

/// The value at `path` in `table`. A repeated or named table is stored under its path
/// as the page writes it (`hooks[]`), so that is tried first.
fn lookup<'a>(table: &'a toml::Table, path: &str) -> Option<&'a toml::Value> {
    if let Some((section, key)) = path.rsplit_once('.') {
        if let Some(found) = table.get(section).and_then(|t| t.as_table()?.get(key)) {
            return Some(found);
        }
    }
    let mut parts = path.split('.');
    let mut value = table.get(parts.next()?)?;
    for part in parts {
        value = value.as_table()?.get(part)?;
    }
    Some(value)
}

fn inline(value: &toml::Value) -> String {
    match value {
        toml::Value::Table(t) if t.is_empty() => "`{}`".to_string(),
        toml::Value::Array(a) if a.is_empty() => "`[]`".to_string(),
        toml::Value::String(s) if s.is_empty() => "`\"\"`".to_string(),
        toml::Value::String(s) => format!("`{}`", toml::Value::String(home_as_tilde(s))),
        other => format!("`{}`", other.to_string().replace('\n', " ")),
    }
}

/// A default under the home folder, written the same on every machine:
/// `~/.putiosync/logs/putio-sync.log`
fn home_as_tilde(text: &str) -> String {
    let home = std::env::var("HOME")
        .or_else(|_| std::env::var("USERPROFILE"))
        .unwrap_or_default();
    match text.strip_prefix(&home) {
        Some(rest) if !home.is_empty() => format!("~{}", rest.replace('\\', "/")),
        _ => text.to_string(),
    }
}

/// Text for a table cell: `|` and a bare `<` escaped, and rustdoc links (``[`Config::x`]``) left as
/// plain code, since the book has nothing to link them to
fn cell(text: &str) -> String {
    let text = text
        .replace("[`", "`")
        .replace("`]", "`")
        .replace('|', "\\|");
    // `<token>` outside a code span would be read as an HTML tag
    let mut out = String::new();
    let mut code = false;
    for c in text.chars() {
        match c {
            '`' => {
                code = !code;
                out.push(c);
            }
            '<' if !code => out.push_str("&lt;"),
            c => out.push(c),
        }
    }
    out
}

/// `Config::default()` as TOML, with the sections serde leaves out while they are at
/// their defaults put back
fn defaults() -> toml::Table {
    use putio_sync_core::config as c;
    let mut table = toml::Table::try_from(Config::default()).expect("the default config is TOML");
    fn put<T: serde::Serialize>(table: &mut toml::Table, key: &str, value: T) {
        let value = toml::Value::try_from(value).unwrap_or_else(|e| panic!("[{key}]: {e}"));
        let toml::Value::Table(new) = value else {
            panic!("[{key}] is not a table");
        };
        let slot = table
            .entry(key.to_string())
            .or_insert_with(|| toml::Value::Table(toml::Table::new()));
        let toml::Value::Table(old) = slot else {
            panic!("[{key}] is not a table");
        };
        for (k, v) in new {
            old.entry(k).or_insert(v);
        }
    }
    put(&mut table, "putio", c::PutioConfig::default());
    put(
        &mut table,
        "provider",
        putio_sync_core::provider::CloudProviderConfig::default(),
    );
    put(&mut table, "updates", c::UpdatesConfig::default());
    put(&mut table, "ui", c::UiConfig::default());
    put(
        &mut table,
        "database",
        putio_sync_core::database::DatabaseConfig::default(),
    );
    put(
        &mut table,
        "sign_in",
        putio_sync_core::sign_in::SignInConfig::default(),
    );
    put(
        &mut table,
        "organise",
        putio_sync_core::organise::OrganiseConfig::default(),
    );
    put(
        &mut table,
        "plugin_registry",
        putio_sync_core::plugins::PluginRegistryConfig::default(),
    );
    put(
        &mut table,
        "usage_stats",
        putio_sync_core::usage_stats::UsageStatsConfig::default(),
    );
    put(
        &mut table,
        "search",
        putio_sync_core::search::SearchConfig::default(),
    );
    // Tables that are absent, repeated or left out while empty: their own defaults,
    // stored under the path the page uses
    let mut at = |path: &str, value: toml::Value| {
        let old = table.remove(path);
        let mut new = match value {
            toml::Value::Table(t) => t,
            other => panic!("[{path}] is not a table: {other}"),
        };
        if let Some(toml::Value::Table(old)) = old {
            new.extend(old);
        }
        table.insert(path.to_string(), toml::Value::Table(new));
    };
    let value = |v: &dyn Fn() -> Result<toml::Value, toml::ser::Error>| v().unwrap();
    at(
        "notifications.smtp",
        value(&|| toml::Value::try_from(putio_sync_core::email::SmtpConfig::default())),
    );
    at(
        "subtitles.opensubtitles",
        value(
            &|| toml::Value::try_from(putio_sync_core::subtitles::OpenSubtitlesConfig::default()),
        ),
    );
    at(
        "sign_in.password",
        value(&|| toml::Value::try_from(putio_sync_core::sign_in::PasswordConfig::default())),
    );
    for provider in ["google", "github", "discord"] {
        at(
            &format!("sign_in.{provider}"),
            value(&|| toml::Value::try_from(putio_sync_core::sign_in::ProviderConfig::default())),
        );
    }
    at(
        "hooks[]",
        value(&|| toml::Value::try_from(putio_sync_core::hooks::HookConfig::default())),
    );
    at(
        "plugins[]",
        value(&|| toml::Value::try_from(putio_sync_core::plugins::PluginSettings::default())),
    );
    at(
        "profile",
        value(&|| toml::Value::try_from(putio_sync_core::profile::ProfileConfig::default())),
    );
    at(
        "providers.<name>",
        value(&|| toml::Value::try_from(putio_sync_core::provider::ProviderSection::default())),
    );
    // Settings serde leaves out while they are at their defaults
    let config = Config::default();
    let mut set = |path: &str, key: &str, value: toml::Value| {
        let slot = table
            .entry(path.to_string())
            .or_insert_with(|| toml::Value::Table(toml::Table::new()));
        slot.as_table_mut()
            .unwrap()
            .entry(key.to_string())
            .or_insert(value);
    };
    set("", "plugin_editor", config.plugin_editor.into());
    set("profile", "language", String::new().into());
    set(
        "subtitles",
        "min_confidence",
        i64::from(config.subtitles.min_confidence).into(),
    );
    set(
        "sign_in",
        "session_hours",
        i64::from(config.sign_in.session_hours).into(),
    );
    set(
        "auth",
        "auth_method",
        toml::Value::try_from(c::AuthMethod::default()).unwrap(),
    );
    table
}

fn heading(path: &str) -> String {
    if path.is_empty() {
        return "Top level".to_string();
    }
    if path.ends_with("[]") {
        format!("[[{}]]", path.trim_end_matches("[]").replace("[]", ""))
    } else {
        format!("[{}]", path.replace("[]", ""))
    }
}

fn generate() -> (String, Vec<Row>, Vec<String>) {
    let src = sources();
    let mut walk = Walk {
        src: &src,
        sections: Vec::new(),
        unknown: BTreeSet::new(),
        stack: Vec::new(),
        file: PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src/config.rs"),
    };
    walk.walk("Config", "", "");
    assert!(
        walk.unknown.is_empty(),
        "config field types the reference can't describe (add them to LEAF_TYPES): {:?}",
        walk.unknown
    );
    let defaults = defaults();
    let mut out = String::new();
    out.push_str("# Config reference\n\n");
    out.push_str(
        "<!-- Generated by putio-sync-core/tests/config_reference.rs from the config structs.\n     \
         Do not edit: run `make config-reference`. -->\n\n",
    );
    out.push_str(
        "Every setting `config.toml` takes, generated from the code, so it matches the build it \
         ships with. [Configuration](configuration.md) explains the settings by task, and \
         [config.example.toml](../../../config.example.toml) is a commented file to start from.\n\n\
         - **Default** is what a missing key means. *unset* means the setting is off or decided \
         elsewhere; *required* means a table that has this key must set it.\n\
         - **Environment** is a variable that overrides the key. It wins over the file.\n\
         - **Applies** says what a change needs: *live* is picked up while the daemon runs (a \
         saved file or the Settings page), *restart* is read once at startup. Under `server` \
         (not `daemon`), changes to the watcher and the listeners also need a restart; \
         [Live configuration changes](sync-and-watch.md#live-configuration-changes) says how a \
         reload works.\n\
         - `[[name]]` is a table you can repeat, and `<name>` stands for a name you choose.\n\n",
    );
    let mut all = Vec::new();
    let mut undocumented = Vec::new();
    let mut no_default = Vec::new();
    for section in &walk.sections {
        if section.rows.is_empty() {
            continue;
        }
        let depth = if section.path.contains('.') {
            "###"
        } else {
            "##"
        };
        out.push_str(&format!("{depth} `{}`\n\n", heading(&section.path)));
        if !section.doc.is_empty() {
            out.push_str(&format!("{}\n\n", section.doc));
        }
        out.push_str("| Key | Type | Default | Environment | Applies | Description |\n");
        out.push_str("|-----|------|---------|-------------|---------|-------------|\n");
        let top = section.path.split(['.', '[']).next().unwrap_or("");
        for row in &section.rows {
            let name = row.key.rsplit('.').next().unwrap();
            let found = if section.path.is_empty() {
                defaults
                    .get("")
                    .and_then(|t| t.as_table()?.get(name))
                    .or_else(|| defaults.get(name))
            } else {
                lookup(&defaults, &row.key)
            };
            let default = match found {
                // A struct's own `Default` fills a key serde insists on: say so instead
                _ if row.required => "required".to_string(),
                Some(v) => inline(v),
                None => match (row.empty, row.required) {
                    (Some(e), _) => e.to_string(),
                    (None, true) => "required".to_string(),
                    (None, false) => {
                        no_default.push(row.key.clone());
                        String::new()
                    }
                },
            };
            let env: Vec<String> = ENV
                .iter()
                .filter(|(k, _, _)| *k == row.key)
                .map(|(_, var, note)| {
                    if note.is_empty() {
                        format!("`{var}`")
                    } else {
                        format!("`{var}` ({note})")
                    }
                })
                .collect();
            // A top-level key is its own section in RESTART_ONLY's terms
            let restart = if section.path.is_empty() {
                putio_sync_core::restart::needs_restart(name, "")
            } else {
                let key_in_top = row.key[top.len()..].trim_start_matches('.');
                let first = key_in_top.split(['.', '[']).next().unwrap_or(key_in_top);
                // A provider's sign-in is taken by the running daemon (071), though the
                // rest of `[providers.<name>]` is read at startup
                let signin = top == "providers"
                    && putio_sync_core::provider::SIGNIN_KEYS
                        .iter()
                        .any(|k| key_in_top.rsplit('.').next() == Some(*k));
                !signin && putio_sync_core::restart::needs_restart(top, first)
            };
            if row.doc.is_empty() {
                undocumented.push(row.key.clone());
            }
            out.push_str(&format!(
                "| `{}` | {} | {} | {} | {} | {} |\n",
                name,
                cell(&row.ty),
                cell(&default),
                env.join(", "),
                if restart { "restart" } else { "live" },
                cell(&row.doc),
            ));
            all.push(row.clone());
        }
        out.push('\n');
    }
    assert!(
        no_default.is_empty(),
        "settings whose default `defaults()` does not know: {no_default:?}"
    );
    out.push_str("## Other environment variables\n\n");
    out.push_str("These are read too, but set no key of `config.toml`.\n\n");
    out.push_str("| Variable | What it does |\n|----------|--------------|\n");
    for (var, text) in OTHER_ENV {
        out.push_str(&format!("| `{var}` | {} |\n", cell(text)));
    }
    (out, all, undocumented)
}

#[test]
fn config_reference_page_is_current() {
    let (page, rows, _) = generate();
    assert!(rows.len() > 200, "only {} settings found", rows.len());
    let path = repo().join(PAGE);
    if std::env::var_os("UPDATE_CONFIG_REFERENCE").is_some() {
        std::fs::write(&path, &page).unwrap();
        return;
    }
    let have = std::fs::read_to_string(&path)
        .unwrap_or_default()
        .replace("\r\n", "\n");
    assert!(
        have == page,
        "{PAGE} is out of date: run `make config-reference` and commit the result"
    );
}

/// Every setting has a description, taken from its field's doc comment
#[test]
fn every_setting_is_described() {
    let (_, _, undocumented) = generate();
    assert!(
        undocumented.is_empty(),
        "config fields without a doc comment: {undocumented:?}"
    );
}

/// The walk over the sources finds what serde really reads: every key of the default
/// config is a row, and every environment variable names a row
#[test]
fn reference_covers_the_default_config() {
    let (_, rows, _) = generate();
    let keys: BTreeSet<&str> = rows.iter().map(|r| r.key.as_str()).collect();
    fn leaves(prefix: &str, table: &toml::Table, out: &mut Vec<String>) {
        for (k, v) in table {
            let key = if prefix.is_empty() {
                k.clone()
            } else {
                format!("{prefix}.{k}")
            };
            match v {
                toml::Value::Table(t) => leaves(&key, t, out),
                _ => out.push(key),
            }
        }
    }
    let mut found = Vec::new();
    leaves("", &defaults(), &mut found);
    let missing: Vec<&String> = found
        .iter()
        .filter(|k| !keys.contains(k.as_str()))
        // A table-valued setting (a map of names) is one row
        .filter(|k| !keys.iter().any(|row| k.starts_with(&format!("{row}."))))
        .collect();
    assert!(missing.is_empty(), "not in the reference: {missing:?}");
    for (key, var, _) in ENV {
        assert!(
            keys.contains(key),
            "{var} names {key}, which is not a setting"
        );
    }
}

/// [`ENV`], [`OTHER_ENV`] and [`NOT_INPUTS`] together name every `PUTIO_SYNC_*` variable
/// in the workspace's sources, so a new one has to be put in the reference
#[test]
fn every_environment_variable_is_accounted_for() {
    let mut files = Vec::new();
    for entry in std::fs::read_dir(repo()).unwrap() {
        let dir = entry.unwrap().path();
        let name = dir.file_name().unwrap().to_string_lossy().into_owned();
        if name.starts_with("putio-sync-") && dir.join("src").is_dir() {
            rust_files(&dir.join("src"), &mut files);
        }
    }
    assert!(files.len() > 100, "found only {} source files", files.len());
    let known: BTreeSet<&str> = ENV
        .iter()
        .map(|(_, var, _)| *var)
        .chain(
            OTHER_ENV
                .iter()
                .map(|(var, _)| *var)
                // Not a `PUTIO_SYNC_*` name, so the source walk does not look for it
                .filter(|var| var.starts_with("PUTIO_SYNC_")),
        )
        .chain(NOT_INPUTS.iter().copied())
        .collect();
    let mut found = BTreeSet::new();
    for path in files {
        let text = std::fs::read_to_string(&path).unwrap();
        let mut rest = text.as_str();
        while let Some(at) = rest.find("PUTIO_SYNC_") {
            let tail = &rest[at..];
            let end = tail
                .find(|c: char| !(c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_'))
                .unwrap_or(tail.len());
            found.insert(tail[..end].to_string());
            rest = &tail[end..];
        }
    }
    let unknown: Vec<&String> = found
        .iter()
        .filter(|v| !known.contains(v.as_str()))
        .collect();
    assert!(
        unknown.is_empty(),
        "environment variables missing from the config reference test's tables: {unknown:?}"
    );
    let gone: Vec<&&str> = known.iter().filter(|v| !found.contains(**v)).collect();
    assert!(gone.is_empty(), "no longer in the sources: {gone:?}");
}
