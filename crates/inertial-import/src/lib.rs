use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::fmt;
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

#[derive(Debug, PartialEq, Eq)]
pub struct Profile {
    pub dir: String,
    pub name: String,
}

#[derive(Debug)]
pub struct Extension {
    pub id: String,
    pub name: String,
    pub version: String,
    pub manifest_version: u64,
    pub location: String,
    pub permissions: Vec<String>,
    pub enabled: bool,
    pub source_dir: Option<PathBuf>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum SkipReason {
    Component,
    Policy,
    Builtin,
    Orphan,
}

impl fmt::Display for SkipReason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Component => "component",
            Self::Policy => "policy",
            Self::Builtin => "builtin",
            Self::Orphan => "orphan",
        })
    }
}

#[derive(Debug)]
pub struct SkippedExtension {
    pub id: String,
    pub name: String,
    pub reason: SkipReason,
}

#[derive(Debug)]
pub struct ExtensionList {
    pub extensions: Vec<Extension>,
    pub skipped: Vec<SkippedExtension>,
}

#[derive(Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct ImportedExtension {
    pub id: String,
    pub name: String,
    pub path: PathBuf,
    pub enabled: bool,
}

#[derive(Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct BookmarkItem {
    pub title: String,
    pub url: String,
}

#[derive(Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct BookmarkFolder {
    pub folder: String,
    pub items: Vec<BookmarkItem>,
}

fn read_json(path: &Path) -> Result<Value> {
    let bytes = fs::read(path)?;
    Ok(serde_json::from_slice(
        bytes.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(&bytes),
    )?)
}

fn optional_json(path: &Path) -> Result<Value> {
    match read_json(path) {
        Err(error)
            if error
                .downcast_ref::<io::Error>()
                .is_some_and(|error| error.kind() == io::ErrorKind::NotFound) =>
        {
            Ok(Value::Null)
        }
        result => result,
    }
}

fn single_component(name: &str) -> bool {
    let mut components = Path::new(name).components();
    matches!(components.next(), Some(Component::Normal(_))) && components.next().is_none()
}

pub fn profiles(user_data: &Path) -> Result<Vec<Profile>> {
    let state = read_json(&user_data.join("Local State"))?;
    let mut result = Vec::new();
    if let Some(cache) = state
        .pointer("/profile/info_cache")
        .and_then(Value::as_object)
    {
        for (dir, info) in cache {
            if single_component(dir) && user_data.join(dir).is_dir() {
                result.push(Profile {
                    dir: dir.clone(),
                    name: info["name"].as_str().unwrap_or(dir).to_owned(),
                });
            }
        }
    }
    result.sort_by(|a, b| a.dir.cmp(&b.dir));
    Ok(result)
}

fn profile_path(user_data: &Path, profile: &str) -> Result<PathBuf> {
    let available = profiles(user_data)?;
    if available.iter().any(|item| item.dir == profile) {
        Ok(user_data.join(profile))
    } else {
        Err(format!(
            "Unknown profile {profile:?}. Valid profiles: {}",
            available
                .iter()
                .map(|item| item.dir.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        )
        .into())
    }
}

fn deep_merge(base: &mut Value, incoming: Value) {
    if let (Some(base), Some(incoming)) = (base.as_object_mut(), incoming.as_object()) {
        for (key, value) in incoming {
            deep_merge(
                base.entry(key.clone()).or_insert(Value::Null),
                value.clone(),
            );
        }
    } else {
        *base = incoming;
    }
}

pub fn skip_reason(
    id: &str,
    record: &Value,
    include_builtin: bool,
    forcelist: &[String],
) -> Option<SkipReason> {
    let location = record["location"].as_i64();
    if location == Some(5) {
        Some(SkipReason::Component)
    } else if matches!(location, Some(7 | 9)) || forcelist.iter().any(|item| item == id) {
        Some(SkipReason::Policy)
    } else if location.is_none()
        && record["path"].as_str().is_none()
        && !record["manifest"].is_object()
    {
        Some(SkipReason::Orphan)
    } else if !include_builtin
        && (location == Some(10)
            || record["was_installed_by_default"] == true
            || matches!(
                id,
                "nmmhkkegccagdldgiimedpiccmgmieda"
                    | "ghbmnnjooekpmoecnnnilnnbdlolhkhi"
                    | "lmjegmlicamnimmfhcmpkclmigmmcbeh"
            ))
    {
        Some(SkipReason::Builtin)
    } else {
        None
    }
}

fn version_parts(name: &str) -> Option<Vec<u64>> {
    name.split(['.', '_'])
        .map(|part| part.parse().ok())
        .collect()
}

fn extension_dir(profile: &Path, id: &str, record: &Value) -> Result<Option<PathBuf>> {
    if let Some(path) = record["path"].as_str() {
        let path = Path::new(path);
        let resolved = if path.is_absolute() {
            path.to_owned()
        } else {
            profile.join("Extensions").join(path)
        };
        if resolved.is_dir() {
            return Ok(Some(resolved));
        }
    }
    let root = profile.join("Extensions").join(id);
    if !root.is_dir() {
        return Ok(None);
    }
    let mut versions = Vec::new();
    for entry in fs::read_dir(root)? {
        let entry = entry?;
        if entry.path().is_dir() {
            if let Some(parts) = version_parts(&entry.file_name().to_string_lossy()) {
                versions.push((parts, entry.path()));
            }
        }
    }
    versions.sort();
    Ok(versions.pop().map(|(_, path)| path))
}

fn extension_name(manifest: &Value, dir: Option<&Path>, id: &str) -> String {
    let raw = manifest["name"].as_str().unwrap_or(id);
    if let (Some(key), Some(dir)) = (
        raw.strip_prefix("__MSG_")
            .and_then(|s| s.strip_suffix("__")),
        dir,
    ) {
        let mut locales = Vec::new();
        if let Some(locale) = manifest["default_locale"]
            .as_str()
            .filter(|s| single_component(s))
        {
            locales.push(locale);
        }
        locales.extend(["en", "en_US"]);
        for locale in locales {
            if let Ok(messages) =
                read_json(&dir.join("_locales").join(locale).join("messages.json"))
            {
                if let Some(message) = messages.as_object().and_then(|object| {
                    object.iter().find_map(|(name, value)| {
                        name.eq_ignore_ascii_case(key)
                            .then(|| value["message"].as_str())
                            .flatten()
                    })
                }) {
                    return message.to_owned();
                }
            }
        }
    }
    raw.to_owned()
}

pub fn list_extensions(
    user_data: &Path,
    profile: &str,
    include_builtin: bool,
    forcelist: &[String],
) -> Result<ExtensionList> {
    let profile = profile_path(user_data, profile)?;
    let mut records = Value::Object(Default::default());
    for filename in ["Preferences", "Secure Preferences"] {
        let prefs = optional_json(&profile.join(filename))?;
        if let Some(settings) = prefs
            .pointer("/extensions/settings")
            .filter(|v| v.is_object())
        {
            deep_merge(&mut records, settings.clone());
        }
    }
    let mut result = ExtensionList {
        extensions: Vec::new(),
        skipped: Vec::new(),
    };
    for (id, record) in records.as_object().unwrap() {
        if !single_component(id) {
            return Err(format!("Invalid extension id: {id:?}").into());
        }
        let reason = skip_reason(id, record, include_builtin, forcelist);
        let dir = if reason.is_none() || reason == Some(SkipReason::Builtin) {
            extension_dir(&profile, id, record)?
        } else {
            None
        };
        let manifest = dir
            .as_ref()
            .and_then(|dir| read_json(&dir.join("manifest.json")).ok())
            .filter(Value::is_object)
            .unwrap_or_else(|| record["manifest"].clone());
        let name = extension_name(&manifest, dir.as_deref(), id);
        if let Some(reason) = reason {
            result.skipped.push(SkippedExtension {
                id: id.clone(),
                name,
                reason,
            });
            continue;
        }
        let mut permissions = Vec::new();
        for field in ["permissions", "host_permissions"] {
            if let Some(values) = manifest[field].as_array() {
                for permission in values.iter().filter_map(Value::as_str) {
                    if !permissions.iter().any(|value| value == permission) {
                        permissions.push(permission.to_owned());
                    }
                }
            }
        }
        let disabled = match &record["disable_reasons"] {
            Value::Array(reasons) => !reasons.is_empty(),
            Value::Number(reason) => reason.as_i64() != Some(0),
            _ => false,
        };
        let location = match record["location"].as_i64() {
            Some(1) => "internal",
            Some(2) => "external_pref",
            Some(3) => "external_registry",
            Some(4) => "unpacked",
            Some(5) => "component",
            Some(6) => "external_pref_download",
            Some(7) => "external_policy_download",
            Some(8) => "command_line",
            Some(9) => "external_policy",
            Some(10) => "external_component",
            _ => "unknown",
        };
        result.extensions.push(Extension {
            id: id.clone(),
            name,
            version: manifest["version"].as_str().unwrap_or("").to_owned(),
            manifest_version: manifest["manifest_version"].as_u64().unwrap_or(0),
            location: location.to_owned(),
            permissions,
            enabled: !disabled && record["state"].as_i64() != Some(0),
            source_dir: dir,
        });
    }
    result.extensions.sort_by(|a, b| a.id.cmp(&b.id));
    result.skipped.sort_by(|a, b| a.id.cmp(&b.id));
    Ok(result)
}

pub fn bookmarks(profile: &Path) -> Result<Vec<BookmarkFolder>> {
    fn visit(node: &Value, path: String, result: &mut Vec<BookmarkFolder>) {
        let Some(children) = node["children"].as_array() else {
            return;
        };
        let items: Vec<_> = children
            .iter()
            .filter(|child| child["type"] == "url")
            .filter_map(|child| {
                Some(BookmarkItem {
                    title: child["name"].as_str()?.to_owned(),
                    url: child["url"].as_str()?.to_owned(),
                })
            })
            .collect();
        if !items.is_empty() {
            result.push(BookmarkFolder {
                folder: path.clone(),
                items,
            });
        }
        for child in children.iter().filter(|child| child["type"] == "folder") {
            visit(
                child,
                format!("{path}/{}", child["name"].as_str().unwrap_or("")),
                result,
            );
        }
    }
    let data = optional_json(&profile.join("Bookmarks"))?;
    let mut result = Vec::new();
    for (key, name) in [
        ("bookmark_bar", "Bookmarks bar"),
        ("other", "Other bookmarks"),
        ("synced", "Mobile bookmarks"),
    ] {
        visit(&data["roots"][key], name.to_owned(), &mut result);
    }
    Ok(result)
}

fn resolved_path(path: &Path) -> Result<PathBuf> {
    let absolute = std::path::absolute(path)?;
    if absolute.exists() {
        return Ok(fs::canonicalize(absolute)?);
    }
    let parent = absolute.parent().ok_or("Output path has no parent")?;
    Ok(resolved_path(parent)?.join(absolute.file_name().ok_or("Invalid output path")?))
}

fn copy_dir(source: &Path, destination: &Path) -> Result<()> {
    fs::create_dir_all(destination)?;
    for entry in fs::read_dir(source)? {
        let entry = entry?;
        let kind = entry.file_type()?;
        if kind.is_symlink() {
            return Err(format!("Cannot copy symbolic link: {}", entry.path().display()).into());
        }
        let target = destination.join(entry.file_name());
        if kind.is_dir() {
            copy_dir(&entry.path(), &target)?;
        } else if kind.is_file() {
            fs::copy(entry.path(), target)?;
        }
    }
    Ok(())
}

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

fn atomic_json(path: &Path, value: &impl Serialize) -> Result<()> {
    let parent = path.parent().ok_or("JSON path has no parent")?;
    let temp = parent.join(format!(
        ".{}.{}-{}.tmp",
        path.file_name()
            .ok_or("Invalid JSON path")?
            .to_string_lossy(),
        std::process::id(),
        TEMP_COUNTER.fetch_add(1, Ordering::Relaxed)
    ));
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temp)?;
    let result = (|| -> Result<()> {
        serde_json::to_writer_pretty(&mut file, value)?;
        file.write_all(b"\n")?;
        file.sync_all()?;
        drop(file);
        fs::rename(&temp, path)?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(temp);
    }
    result
}

pub fn run(
    user_data: &Path,
    profile: &str,
    output: &Path,
    include_builtin: bool,
    forcelist: &[String],
    only: Option<&[String]>,
) -> Result<Vec<ImportedExtension>> {
    let listed = list_extensions(user_data, profile, include_builtin, forcelist)?;
    let bookmark_folders = bookmarks(&profile_path(user_data, profile)?)?;
    let chrome = fs::canonicalize(user_data)?;
    let output = resolved_path(output)?;
    let extension_root = resolved_path(&output.join("extensions"))?;
    let import_root = resolved_path(&output.join("import"))?;
    for target in [&output, &extension_root, &import_root] {
        if target.starts_with(&chrome) {
            return Err("Output must be outside Chrome's User Data directory".into());
        }
    }
    let index_path = output.join("extensions.json");
    if index_path.exists() && fs::canonicalize(&index_path)?.starts_with(&chrome) {
        return Err("Extension index points into Chrome's User Data directory".into());
    }
    let existing = optional_json(&index_path)?;
    let mut merged: BTreeMap<String, ImportedExtension> = if existing.is_null() {
        BTreeMap::new()
    } else {
        serde_json::from_value::<Vec<ImportedExtension>>(existing)?
            .into_iter()
            .map(|extension| (extension.id.clone(), extension))
            .collect()
    };
    let selected: Vec<_> = listed
        .extensions
        .into_iter()
        .filter(|extension| only.is_none_or(|ids| ids.contains(&extension.id)))
        .collect();
    for extension in &selected {
        let source = extension.source_dir.as_ref().ok_or_else(|| {
            format!(
                "Extension {} has no installed version directory",
                extension.id
            )
        })?;
        let source = fs::canonicalize(source)?;
        let target = resolved_path(&extension_root.join(&extension.id))?;
        if target.starts_with(&chrome) || source.starts_with(&target) || target.starts_with(&source)
        {
            return Err(format!("Unsafe extension destination: {}", target.display()).into());
        }
    }
    fs::create_dir_all(&extension_root)?;
    fs::create_dir_all(&import_root)?;
    let mut imported = Vec::new();
    for extension in selected {
        let destination = extension_root.join(&extension.id);
        if destination.exists() {
            fs::remove_dir_all(&destination)?;
        }
        copy_dir(extension.source_dir.as_ref().unwrap(), &destination)?;
        imported.push(ImportedExtension {
            id: extension.id,
            name: extension.name,
            path: fs::canonicalize(destination)?,
            enabled: extension.enabled,
        });
    }
    for extension in &imported {
        merged.insert(
            extension.id.clone(),
            ImportedExtension {
                id: extension.id.clone(),
                name: extension.name.clone(),
                path: extension.path.clone(),
                enabled: extension.enabled,
            },
        );
    }
    atomic_json(&index_path, &merged.into_values().collect::<Vec<_>>())?;
    atomic_json(&import_root.join("bookmarks.json"), &bookmark_folders)?;
    Ok(imported)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::time::{SystemTime, UNIX_EPOCH};

    const STORE: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    const DISABLED: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
    const COMPONENT: &str = "cccccccccccccccccccccccccccccccc";
    const POLICY: &str = "dddddddddddddddddddddddddddddddd";
    const FORCED: &str = "eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee";
    const DOCS: &str = "ghbmnnjooekpmoecnnnilnnbdlolhkhi";
    const ORPHAN: &str = "ffffffffffffffffffffffffffffffff";

    struct Fixture {
        root: PathBuf,
        chrome: PathBuf,
        output: PathBuf,
    }

    impl Fixture {
        fn new() -> Self {
            let root = std::env::temp_dir().join(format!(
                "inertial-import-test-{}-{}-{}",
                std::process::id(),
                SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap()
                    .as_nanos(),
                TEMP_COUNTER.fetch_add(1, Ordering::Relaxed)
            ));
            let chrome = root.join("User Data");
            let profile = chrome.join("Default");
            fs::create_dir_all(&profile).unwrap();
            fs::create_dir_all(chrome.join("Profile 2")).unwrap();
            write_json(
                &chrome.join("Local State"),
                &json!({"profile":{"info_cache":{
                    "Default":{"name":"Personal","gaia_name":"Aditya"},
                    "Profile 2":{"name":"School","gaia_name":"Other"},
                    "Profile 3":{"name":"Deleted"}
                }}}),
                false,
            );
            write_json(
                &profile.join("Preferences"),
                &json!({"extensions":{"settings":{
                    STORE:{"location":1,"disable_reasons":[8],"manifest":{
                        "name":"Old name","version":"0.1","manifest_version":3,
                        "permissions":["storage"],"default_locale":"en_US"
                    }},
                    DISABLED:{"location":1,"path":format!("{DISABLED}\\2.0_0"),
                        "manifest":{"name":"Disabled embedded","version":"2.0","manifest_version":2}},
                    COMPONENT:{"location":5,"manifest":{"name":"Chrome component"}},
                    POLICY:{"location":9,"manifest":{"name":"Managed extension"}},
                    FORCED:{"location":1,"manifest":{"name":"Forcelisted extension"}},
                    DOCS:{"location":1,"was_installed_by_default":true,
                        "manifest":{"name":"Google Docs Offline","version":"1.0","manifest_version":3}},
                    ORPHAN:{"state":1}
                }}}),
                true,
            );
            write_json(
                &profile.join("Secure Preferences"),
                &json!({"extensions":{"settings":{
                    STORE:{"disable_reasons":[],"manifest":{"name":"__MSG_appName__"}},
                    DISABLED:{"disable_reasons":[1]}
                }}}),
                true,
            );
            for version in ["1.9.0_0", "1.10.0_0"] {
                let dir = profile.join("Extensions").join(STORE).join(version);
                fs::create_dir_all(&dir).unwrap();
                write_json(
                    &dir.join("manifest.json"),
                    &json!({"name":"__MSG_appName__","version":version.split('_').next().unwrap(),
                        "manifest_version":3,"default_locale":"en_US",
                        "permissions":["storage",42,"tabs"],
                        "host_permissions":["https://example.org/*","storage",null]}),
                    true,
                );
                let locale = dir.join("_locales/en_US");
                fs::create_dir_all(&locale).unwrap();
                write_json(
                    &locale.join("messages.json"),
                    &json!({"APPname":{"message":"Localized Store"}}),
                    true,
                );
                fs::create_dir_all(dir.join("assets/nested")).unwrap();
                fs::write(dir.join("assets/nested/script.js"), b"fixture bytes").unwrap();
            }
            let disabled = profile.join("Extensions").join(DISABLED).join("2.0_0");
            fs::create_dir_all(&disabled).unwrap();
            fs::write(disabled.join("payload.txt"), b"embedded manifest fallback").unwrap();
            write_json(
                &profile.join("Bookmarks"),
                &json!({"roots":{
                    "bookmark_bar":{"children":[
                        {"type":"url","name":"Home","url":"https://home.example/"},
                        {"type":"folder","name":"Dev","children":[
                            {"type":"url","name":"Rust","url":"https://www.rust-lang.org/"},
                            {"type":"folder","name":"Tools","children":[
                                {"type":"url","name":"Cargo","url":"https://doc.rust-lang.org/cargo/"}
                            ]}
                        ]},
                        {"type":"folder","name":"Empty","children":[]}
                    ]},
                    "other":{"children":[{"type":"url","name":"Other","url":"https://other.example/"}]},
                    "synced":{"children":[{"type":"url","name":"Mobile","url":"https://mobile.example/"}]}
                }}),
                false,
            );
            let output = root.join("out");
            Self {
                root,
                chrome,
                output,
            }
        }

        fn list(&self, include_builtin: bool) -> ExtensionList {
            list_extensions(
                &self.chrome,
                "Default",
                include_builtin,
                &[FORCED.to_owned()],
            )
            .unwrap()
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            fs::remove_dir_all(&self.root).unwrap();
        }
    }

    fn write_json(path: &Path, value: &Value, bom: bool) {
        let mut bytes = if bom {
            vec![0xef, 0xbb, 0xbf]
        } else {
            Vec::new()
        };
        bytes.extend(serde_json::to_vec(value).unwrap());
        fs::write(path, bytes).unwrap();
    }

    fn snapshot(root: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
        fn visit(root: &Path, dir: &Path, result: &mut BTreeMap<PathBuf, Vec<u8>>) {
            for entry in fs::read_dir(dir).unwrap() {
                let entry = entry.unwrap();
                let path = entry.path();
                if path.is_dir() {
                    result.insert(path.strip_prefix(root).unwrap().to_owned(), Vec::new());
                    visit(root, &path, result);
                } else {
                    result.insert(
                        path.strip_prefix(root).unwrap().to_owned(),
                        fs::read(&path).unwrap(),
                    );
                }
            }
        }
        let mut result = BTreeMap::new();
        visit(root, root, &mut result);
        result
    }

    #[test]
    fn lists_existing_profiles_and_reports_unknown_profiles() {
        let fixture = Fixture::new();
        assert_eq!(
            profiles(&fixture.chrome).unwrap(),
            vec![
                Profile {
                    dir: "Default".into(),
                    name: "Personal".into()
                },
                Profile {
                    dir: "Profile 2".into(),
                    name: "School".into()
                }
            ]
        );
        let error = list_extensions(&fixture.chrome, "Missing", false, &[])
            .unwrap_err()
            .to_string();
        assert!(error.contains("Default"));
        assert!(error.contains("Profile 2"));
        assert!(!error.contains("Profile 3"));
    }

    #[test]
    fn filters_with_explicit_reasons_and_builtin_override() {
        let fixture = Fixture::new();
        let listed = fixture.list(false);
        assert_eq!(listed.extensions.len(), 2);
        for (id, reason) in [
            (COMPONENT, SkipReason::Component),
            (POLICY, SkipReason::Policy),
            (FORCED, SkipReason::Policy),
            (DOCS, SkipReason::Builtin),
            (ORPHAN, SkipReason::Orphan),
        ] {
            assert_eq!(
                listed
                    .skipped
                    .iter()
                    .find(|item| item.id == id)
                    .unwrap()
                    .reason,
                reason
            );
        }
        let included = fixture.list(true);
        assert!(included.extensions.iter().any(|item| item.id == DOCS));
        assert_eq!(included.skipped.len(), 4);
        for location in [7, 9] {
            assert_eq!(
                skip_reason("x", &json!({"location":location}), true, &[]),
                Some(SkipReason::Policy)
            );
        }
        for record in [
            json!({"location":10}),
            json!({"location":1,"was_installed_by_default":true}),
        ] {
            assert_eq!(
                skip_reason("x", &record, false, &[]),
                Some(SkipReason::Builtin)
            );
            assert_eq!(skip_reason("x", &record, true, &[]), None);
        }
        for id in [
            "nmmhkkegccagdldgiimedpiccmgmieda",
            DOCS,
            "lmjegmlicamnimmfhcmpkclmigmmcbeh",
        ] {
            assert_eq!(
                skip_reason(id, &json!({"location":1}), false, &[]),
                Some(SkipReason::Builtin)
            );
        }
    }

    #[test]
    fn reads_bom_localization_numeric_versions_permissions_and_enabled() {
        let fixture = Fixture::new();
        let listed = fixture.list(false);
        let store = listed
            .extensions
            .iter()
            .find(|item| item.id == STORE)
            .unwrap();
        assert_eq!(store.name, "Localized Store");
        assert_eq!(store.version, "1.10.0");
        assert_eq!(store.manifest_version, 3);
        assert_eq!(store.location, "internal");
        assert_eq!(
            store.permissions,
            ["storage", "tabs", "https://example.org/*"]
        );
        assert!(store.enabled);
        assert!(store.source_dir.as_ref().unwrap().ends_with("1.10.0_0"));
        let disabled = listed
            .extensions
            .iter()
            .find(|item| item.id == DISABLED)
            .unwrap();
        assert!(!disabled.enabled);
        assert_eq!(disabled.name, "Disabled embedded");
        assert_eq!(disabled.manifest_version, 2);
    }

    #[test]
    fn deep_merges_preferences_and_honors_old_state_and_disable_reasons() {
        let fixture = Fixture::new();
        let profile = fixture.chrome.join("Default");
        let mut secure = read_json(&profile.join("Secure Preferences")).unwrap();
        secure["extensions"]["settings"][STORE]["disable_reasons"] = json!(0);
        write_json(&profile.join("Secure Preferences"), &secure, false);
        fs::remove_file(
            profile
                .join("Extensions")
                .join(STORE)
                .join("1.10.0_0/manifest.json"),
        )
        .unwrap();
        let store = fixture.list(false).extensions.remove(0);
        assert_eq!(store.name, "Localized Store");
        assert_eq!(store.version, "0.1");
        assert_eq!(store.permissions, ["storage"]);
        assert!(store.enabled);
        secure["extensions"]["settings"][STORE]["state"] = json!(0);
        write_json(&profile.join("Secure Preferences"), &secure, false);
        assert!(!fixture.list(false).extensions[0].enabled);
        secure["extensions"]["settings"][STORE]["state"] = json!(1);
        secure["extensions"]["settings"][STORE]["disable_reasons"] = json!(2);
        write_json(&profile.join("Secure Preferences"), &secure, false);
        assert!(!fixture.list(false).extensions[0].enabled);
    }

    #[test]
    fn resolves_locale_fallbacks_and_keeps_unresolved_names() {
        let fixture = Fixture::new();
        let dir = fixture
            .chrome
            .join("Default/Extensions")
            .join(STORE)
            .join("1.10.0_0");
        fs::create_dir_all(dir.join("_locales/en")).unwrap();
        write_json(
            &dir.join("_locales/en/messages.json"),
            &json!({"appname":{"message":"English fallback"}}),
            false,
        );
        assert_eq!(
            extension_name(
                &json!({"name":"__MSG_appName__","default_locale":"fr"}),
                Some(&dir),
                STORE
            ),
            "English fallback"
        );
        assert_eq!(
            extension_name(&json!({"name":"__MSG_appName__"}), Some(&dir), STORE),
            "English fallback"
        );
        fs::remove_file(dir.join("_locales/en/messages.json")).unwrap();
        assert_eq!(
            extension_name(&json!({"name":"__MSG_appName__"}), Some(&dir), STORE),
            "Localized Store"
        );
        assert_eq!(
            extension_name(&json!({"name":"__MSG_unknown__"}), Some(&dir), STORE),
            "__MSG_unknown__"
        );
    }

    #[test]
    fn resolves_absolute_and_missing_explicit_paths() {
        let fixture = Fixture::new();
        let profile = fixture.chrome.join("Default");
        let absolute = profile.join("Extensions").join(STORE).join("1.9.0_0");
        assert_eq!(
            extension_dir(&profile, STORE, &json!({"path":absolute})).unwrap(),
            Some(absolute)
        );
        assert!(extension_dir(&profile, STORE, &json!({"path":"missing"}))
            .unwrap()
            .unwrap()
            .ends_with("1.10.0_0"));
    }

    #[test]
    fn flattens_bookmarks_and_handles_missing_files() {
        let fixture = Fixture::new();
        let profile = fixture.chrome.join("Default");
        let folders = bookmarks(&profile).unwrap();
        assert_eq!(
            folders
                .iter()
                .map(|folder| folder.folder.as_str())
                .collect::<Vec<_>>(),
            [
                "Bookmarks bar",
                "Bookmarks bar/Dev",
                "Bookmarks bar/Dev/Tools",
                "Other bookmarks",
                "Mobile bookmarks"
            ]
        );
        assert_eq!(
            folders[1].items,
            vec![BookmarkItem {
                title: "Rust".into(),
                url: "https://www.rust-lang.org/".into()
            }]
        );
        assert!(bookmarks(&fixture.chrome.join("Profile 2"))
            .unwrap()
            .is_empty());
    }

    #[test]
    fn run_copies_only_selected_merges_replaces_and_never_changes_chrome() {
        let fixture = Fixture::new();
        let before = snapshot(&fixture.chrome);
        fs::create_dir_all(fixture.output.join("extensions").join(STORE)).unwrap();
        fs::write(
            fixture
                .output
                .join("extensions")
                .join(STORE)
                .join("stale.txt"),
            b"old",
        )
        .unwrap();
        write_json(
            &fixture.output.join("extensions.json"),
            &json!([
                {"id":"keep","name":"Existing","path":fixture.root.join("existing"),"enabled":true},
                {"id":STORE,"name":"Old store","path":fixture.root.join("old"),"enabled":false}
            ]),
            false,
        );
        let imported = run(
            &fixture.chrome,
            "Default",
            &fixture.output,
            false,
            &[FORCED.to_owned()],
            Some(&[STORE.to_owned()]),
        )
        .unwrap();
        assert_eq!(imported.len(), 1);
        assert_eq!(imported[0].id, STORE);
        assert!(imported[0].path.is_absolute());
        assert!(imported[0].enabled);
        assert!(!imported[0].path.join("stale.txt").exists());
        assert_eq!(
            fs::read(imported[0].path.join("assets/nested/script.js")).unwrap(),
            b"fixture bytes"
        );
        assert!(!fixture.output.join("extensions").join(DISABLED).exists());
        let merged: Vec<ImportedExtension> =
            serde_json::from_value(read_json(&fixture.output.join("extensions.json")).unwrap())
                .unwrap();
        assert_eq!(merged.len(), 2);
        assert_eq!(
            merged.iter().find(|item| item.id == STORE).unwrap(),
            &imported[0]
        );
        assert_eq!(
            merged.iter().find(|item| item.id == "keep").unwrap().name,
            "Existing"
        );
        let written: Vec<BookmarkFolder> = serde_json::from_value(
            read_json(&fixture.output.join("import/bookmarks.json")).unwrap(),
        )
        .unwrap();
        assert_eq!(written, bookmarks(&fixture.chrome.join("Default")).unwrap());
        run(
            &fixture.chrome,
            "Default",
            &fixture.output,
            false,
            &[FORCED.to_owned()],
            Some(&[STORE.to_owned()]),
        )
        .unwrap();
        assert_eq!(snapshot(&fixture.chrome), before);
        assert!(fs::read_dir(&fixture.output).unwrap().all(|entry| !entry
            .unwrap()
            .file_name()
            .to_string_lossy()
            .ends_with(".tmp")));
    }

    #[test]
    fn run_writes_empty_bookmarks_and_rejects_output_inside_chrome() {
        let fixture = Fixture::new();
        run(
            &fixture.chrome,
            "Profile 2",
            &fixture.output,
            false,
            &[],
            None,
        )
        .unwrap();
        assert_eq!(
            read_json(&fixture.output.join("import/bookmarks.json")).unwrap(),
            json!([])
        );
        let before = snapshot(&fixture.chrome);
        assert!(run(
            &fixture.chrome,
            "Default",
            &fixture.chrome.join("output"),
            false,
            &[],
            None
        )
        .is_err());
        assert_eq!(snapshot(&fixture.chrome), before);
    }
}
