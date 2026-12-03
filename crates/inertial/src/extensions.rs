use crate::model::atomic_json;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::HashSet,
    fs, io,
    path::{Component, Path, PathBuf},
};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct IndexEntry {
    pub id: String,
    pub name: String,
    pub path: PathBuf,
    pub enabled: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct ExtensionInfo {
    pub id: String,
    pub name: String,
    pub version: String,
    pub enabled: bool,
    pub icon: String,
    pub path: String,
}

pub fn clean_path(path: &Path) -> String {
    let raw = path.to_string_lossy();
    if let Some(rest) = raw.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{rest}")
    } else if let Some(rest) = raw.strip_prefix(r"\\?\") {
        rest.to_owned()
    } else {
        raw.into_owned()
    }
}

fn normalized_key(path: &Path) -> String {
    let resolved = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    clean_path(&resolved).to_ascii_lowercase()
}

pub fn unpacked_id(path: &Path) -> String {
    let key = normalized_key(path);
    let mut hash: u64 = 0xcbf29ce484222325;
    for byte in key.as_bytes() {
        hash ^= *byte as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    format!("unpacked-{hash:016x}")
}

fn read_json_bom(path: &Path) -> io::Result<Option<Value>> {
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    let slice = bytes.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(&bytes);
    if slice.iter().all(u8::is_ascii_whitespace) {
        return Ok(None);
    }
    serde_json::from_slice(slice)
        .map(Some)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))
}

pub fn read_index(data_dir: &Path) -> Result<Vec<IndexEntry>, String> {
    let path = data_dir.join("extensions.json");
    let Some(value) = read_json_bom(&path).map_err(|error| error.to_string())? else {
        return Ok(Vec::new());
    };
    serde_json::from_value(value).map_err(|error| error.to_string())
}

pub fn write_index(data_dir: &Path, entries: &[IndexEntry]) -> Result<(), String> {
    fs::create_dir_all(data_dir).map_err(|error| error.to_string())?;
    let value = serde_json::to_value(entries).map_err(|error| error.to_string())?;
    atomic_json(&data_dir.join("extensions.json"), &value).map_err(|error| error.to_string())
}

pub fn read_settings_unpacked(data_dir: &Path, fallback_settings: &Value) -> Vec<String> {
    let from_file = read_json_bom(&data_dir.join("settings.json"))
        .ok()
        .flatten()
        .and_then(|value| value.get("unpackedExtensions").cloned());
    let array = from_file.or_else(|| fallback_settings.get("unpackedExtensions").cloned());
    array
        .as_ref()
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .map(str::trim)
                .filter(|path| !path.is_empty())
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

pub fn collect_startup_paths(
    data_dir: &Path,
    settings_unpacked: &[String],
) -> (Vec<String>, Vec<String>) {
    let mut paths = Vec::new();
    let mut warnings = Vec::new();
    let mut seen = HashSet::new();
    let index_entries = match read_index(data_dir) {
        Ok(entries) => entries,
        Err(error) => {
            warnings.push(format!("failed to read extensions.json: {error}"));
            Vec::new()
        }
    };
    let mut consider = |label: String, raw: &Path| {
        let cleaned = clean_path(raw);
        if cleaned.is_empty() {
            warnings.push(format!("skipping extension {label}: empty path"));
            return;
        }
        if cleaned.contains(',') {
            warnings.push(format!(
                "skipping extension {label}: path contains comma: {cleaned}"
            ));
            return;
        }
        let candidate = Path::new(&cleaned);
        if !candidate.is_dir() {
            warnings.push(format!(
                "skipping extension {label}: path does not exist: {cleaned}"
            ));
            return;
        }
        if !candidate.join("manifest.json").is_file() {
            warnings.push(format!(
                "skipping extension {label}: missing manifest.json: {cleaned}"
            ));
            return;
        }
        let key = normalized_key(candidate);
        if seen.insert(key) {
            paths.push(cleaned);
        }
    };
    for entry in index_entries {
        if !entry.enabled {
            continue;
        }
        let label = if entry.name.is_empty() {
            entry.id.clone()
        } else {
            format!("{} ({})", entry.id, entry.name)
        };
        consider(label, &entry.path);
    }
    for path in settings_unpacked {
        consider(
            format!("settings.unpackedExtensions({path})"),
            Path::new(path),
        );
    }
    (paths, warnings)
}

fn single_component(name: &str) -> bool {
    let mut components = Path::new(name).components();
    matches!(components.next(), Some(Component::Normal(_))) && components.next().is_none()
}

fn localized_name(manifest: &Value, dir: &Path, fallback: &str) -> String {
    let raw = manifest["name"].as_str().unwrap_or(fallback);
    if let Some(key) = raw
        .strip_prefix("__MSG_")
        .and_then(|s| s.strip_suffix("__"))
    {
        let mut locales = Vec::new();
        if let Some(locale) = manifest["default_locale"]
            .as_str()
            .filter(|s| single_component(s))
        {
            locales.push(locale);
        }
        locales.extend(["en", "en_US"]);
        for locale in locales {
            if let Ok(Some(messages)) =
                read_json_bom(&dir.join("_locales").join(locale).join("messages.json"))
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

fn base64_encode(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = chunk.get(1).copied().unwrap_or(0) as u32;
        let b2 = chunk.get(2).copied().unwrap_or(0) as u32;
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((triple >> 18) & 63) as usize] as char);
        out.push(TABLE[((triple >> 12) & 63) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((triple >> 6) & 63) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(triple & 63) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

fn pick_icon_relpath(manifest: &Value) -> Option<String> {
    let pick_map = |value: &Value| -> Option<String> {
        if let Some(path) = value.as_str() {
            return Some(path.to_owned());
        }
        let map = value.as_object()?;
        for preferred in ["128", "64", "48", "32", "16"] {
            if let Some(path) = map.get(preferred).and_then(Value::as_str) {
                return Some(path.to_owned());
            }
        }
        map.iter()
            .filter_map(|(k, v)| Some((k.parse::<u32>().unwrap_or(0), v.as_str()?)))
            .max_by_key(|(size, _)| *size)
            .map(|(_, path)| path.to_owned())
    };
    pick_map(&manifest["icons"])
        .or_else(|| pick_map(&manifest["action"]["default_icon"]))
        .or_else(|| pick_map(&manifest["browser_action"]["default_icon"]))
}

fn load_icon_data_uri(dir: &Path, manifest: &Value) -> String {
    let Some(rel) = pick_icon_relpath(manifest) else {
        return String::new();
    };
    let rel_path = Path::new(rel.trim_start_matches(['/', '\\']));
    if rel_path
        .components()
        .any(|c| !matches!(c, Component::Normal(_)))
    {
        return String::new();
    }
    let Ok(root) = fs::canonicalize(dir) else {
        return String::new();
    };
    let Ok(candidate) = fs::canonicalize(root.join(rel_path)) else {
        return String::new();
    };
    if !candidate.starts_with(&root) {
        return String::new();
    }
    let mime = match candidate
        .extension()
        .and_then(|s| s.to_str())
        .map(|s| s.to_ascii_lowercase())
        .as_deref()
    {
        Some("png") => "image/png",
        Some("svg") => "image/svg+xml",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("webp") => "image/webp",
        Some("ico") => "image/x-icon",
        _ => return String::new(),
    };
    let Ok(bytes) = fs::read(&candidate) else {
        return String::new();
    };
    if bytes.is_empty() || bytes.len() > 262_144 {
        return String::new();
    }
    format!("data:{mime};base64,{}", base64_encode(&bytes))
}

fn manifest_metadata(dir: &Path, fallback_name: &str) -> (String, String, String) {
    let manifest = read_json_bom(&dir.join("manifest.json"))
        .ok()
        .flatten()
        .unwrap_or(Value::Null);
    let name = if manifest.is_object() {
        localized_name(&manifest, dir, fallback_name)
    } else {
        fallback_name.to_owned()
    };
    let version = manifest["version"].as_str().unwrap_or("").to_owned();
    let icon = if manifest.is_object() {
        load_icon_data_uri(dir, &manifest)
    } else {
        String::new()
    };
    (name, version, icon)
}

pub fn list_for_ui(data_dir: &Path, settings_unpacked: &[String]) -> Vec<ExtensionInfo> {
    let mut items = Vec::new();
    let mut seen = HashSet::new();
    if let Ok(entries) = read_index(data_dir) {
        for entry in entries {
            let key = normalized_key(&entry.path);
            seen.insert(key);
            let fallback = if entry.name.is_empty() {
                entry.id.as_str()
            } else {
                entry.name.as_str()
            };
            let (manifest_name, version, icon) = manifest_metadata(&entry.path, fallback);
            let name = if entry.name.is_empty() || entry.name.starts_with("__MSG_") {
                manifest_name
            } else {
                entry.name
            };
            items.push(ExtensionInfo {
                id: entry.id,
                name,
                version,
                enabled: entry.enabled,
                icon,
                path: clean_path(&entry.path),
            });
        }
    }
    for raw in settings_unpacked {
        let dir = Path::new(raw);
        let key = normalized_key(dir);
        if !seen.insert(key) {
            continue;
        }
        let id = unpacked_id(dir);
        let fallback = dir.file_name().and_then(|s| s.to_str()).unwrap_or(&id);
        let (name, version, icon) = manifest_metadata(dir, fallback);
        items.push(ExtensionInfo {
            id,
            name,
            version,
            enabled: true,
            icon,
            path: clean_path(dir),
        });
    }
    items
}

pub fn toggle(
    data_dir: &Path,
    id: &str,
    enabled: bool,
    settings_unpacked: &[String],
) -> Result<Vec<IndexEntry>, String> {
    let mut entries = read_index(data_dir)?;
    if let Some(entry) = entries.iter_mut().find(|entry| entry.id == id) {
        entry.enabled = enabled;
        write_index(data_dir, &entries)?;
        return Ok(entries);
    }
    if let Some(raw) = settings_unpacked
        .iter()
        .find(|path| unpacked_id(Path::new(path)) == id)
    {
        let dir = Path::new(raw);
        let fallback = dir.file_name().and_then(|s| s.to_str()).unwrap_or(id);
        let (name, _, _) = manifest_metadata(dir, fallback);
        entries.push(IndexEntry {
            id: id.to_owned(),
            name,
            path: PathBuf::from(clean_path(dir)),
            enabled,
        });
        write_index(data_dir, &entries)?;
        return Ok(entries);
    }
    Err(format!("unknown extension: {id}"))
}

fn delete_if_managed(data_dir: &Path, path: &Path) -> Result<bool, String> {
    let managed_root = data_dir.join("extensions");
    if !managed_root.is_dir() || !path.exists() {
        return Ok(false);
    }
    let meta = fs::symlink_metadata(path).map_err(|error| error.to_string())?;
    if meta.file_type().is_symlink() {
        return Ok(false);
    }
    let canonical_root = fs::canonicalize(&managed_root).map_err(|error| error.to_string())?;
    let canonical_target = fs::canonicalize(path).map_err(|error| error.to_string())?;
    if canonical_target.starts_with(&canonical_root) && canonical_target != canonical_root {
        fs::remove_dir_all(&canonical_target).map_err(|error| error.to_string())?;
        return Ok(true);
    }
    Ok(false)
}

pub fn remove(data_dir: &Path, id: &str) -> Result<Option<(IndexEntry, bool)>, String> {
    let mut entries = read_index(data_dir)?;
    let Some(pos) = entries.iter().position(|entry| entry.id == id) else {
        return Ok(None);
    };
    let removed = entries.remove(pos);
    write_index(data_dir, &entries)?;
    let deleted = delete_if_managed(data_dir, &removed.path)?;
    Ok(Some((removed, deleted)))
}

pub fn add_unpacked(data_dir: &Path, dir: &Path) -> Result<IndexEntry, String> {
    if !dir.is_dir() {
        return Err(format!(
            "extension directory does not exist: {}",
            dir.display()
        ));
    }
    if !dir.join("manifest.json").is_file() {
        return Err(format!("missing manifest.json in {}", dir.display()));
    }
    let canonical = fs::canonicalize(dir).unwrap_or_else(|_| dir.to_path_buf());
    let cleaned = clean_path(&canonical);
    if cleaned.contains(',') {
        return Err("extension path cannot contain a comma".into());
    }
    let key = normalized_key(&canonical);
    let fallback = canonical
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("Unpacked Extension");
    let (name, _, _) = manifest_metadata(&canonical, fallback);
    let mut entries = read_index(data_dir)?;
    if let Some(existing) = entries
        .iter_mut()
        .find(|entry| normalized_key(&entry.path) == key)
    {
        existing.name = name;
        existing.path = PathBuf::from(&cleaned);
        existing.enabled = true;
        let updated = existing.clone();
        write_index(data_dir, &entries)?;
        return Ok(updated);
    }
    let entry = IndexEntry {
        id: unpacked_id(&canonical),
        name,
        path: PathBuf::from(&cleaned),
        enabled: true,
    };
    entries.push(entry.clone());
    write_index(data_dir, &entries)?;
    Ok(entry)
}

pub fn import_default_chrome(
    chrome_user_data: &Path,
    data_dir: &Path,
    forcelist: &[String],
) -> Result<Vec<inertial_import::ImportedExtension>, String> {
    inertial_import::run(
        chrome_user_data,
        "Default",
        data_dir,
        false,
        forcelist,
        None,
    )
    .map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::{SystemTime, UNIX_EPOCH};

    static COUNTER: AtomicU64 = AtomicU64::new(0);

    fn temp_root(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "inertial-ext-test-{tag}-{}-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos(),
            COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn write_ext(dir: &Path, name: &str, version: &str) {
        fs::create_dir_all(dir).unwrap();
        fs::write(
            dir.join("manifest.json"),
            serde_json::to_vec(&json!({
                "manifest_version": 3,
                "name": name,
                "version": version,
                "icons": { "48": "icon.png" }
            }))
            .unwrap(),
        )
        .unwrap();
        fs::write(dir.join("icon.png"), b"\x89PNG\r\n\x1a\nfake").unwrap();
    }

    #[test]
    fn index_read_write_toggle_and_startup_filtering() {
        let root = temp_root("index");
        let data = root.join("data");
        let ext_ok = data.join("extensions/ext1");
        let ext_disabled = data.join("extensions/ext2");
        let ext_missing = data.join("extensions/missing");
        let ext_extra = root.join("unpacked-extra");
        write_ext(&ext_ok, "Alpha", "1.2.3");
        write_ext(&ext_disabled, "Beta", "2.0.0");
        write_ext(&ext_extra, "Gamma", "0.9.0");

        let entries = vec![
            IndexEntry {
                id: "ext1".into(),
                name: "Alpha".into(),
                path: ext_ok.clone(),
                enabled: true,
            },
            IndexEntry {
                id: "ext2".into(),
                name: "Beta".into(),
                path: ext_disabled.clone(),
                enabled: false,
            },
            IndexEntry {
                id: "missing".into(),
                name: "Gone".into(),
                path: ext_missing,
                enabled: true,
            },
        ];
        write_index(&data, &entries).unwrap();
        assert_eq!(read_index(&data).unwrap(), entries);

        let extra = vec![ext_extra.to_string_lossy().into_owned()];
        let (load_paths, warnings) = collect_startup_paths(&data, &extra);
        assert_eq!(load_paths.len(), 2);
        assert!(load_paths.iter().any(|p| Path::new(p) == ext_ok));
        assert!(load_paths.iter().any(|p| Path::new(p) == ext_extra));
        assert_eq!(warnings.len(), 1);
        assert!(warnings[0].contains("missing"));

        let ui = list_for_ui(&data, &extra);
        assert_eq!(ui.len(), 4);
        let alpha = ui.iter().find(|e| e.id == "ext1").unwrap();
        assert_eq!(alpha.version, "1.2.3");
        assert!(alpha.icon.starts_with("data:image/png;base64,"));

        toggle(&data, "ext1", false, &extra).unwrap();
        toggle(&data, "ext2", true, &extra).unwrap();
        let after = read_index(&data).unwrap();
        assert!(!after.iter().find(|e| e.id == "ext1").unwrap().enabled);
        assert!(after.iter().find(|e| e.id == "ext2").unwrap().enabled);

        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn remove_deletes_only_managed_copies_under_data_dir() {
        let root = temp_root("remove");
        let data = root.join("data");
        let managed = data.join("extensions/managed1");
        let external = root.join("user-dev-ext");
        write_ext(&managed, "Managed", "1.0");
        write_ext(&external, "External", "1.0");

        write_index(
            &data,
            &[IndexEntry {
                id: "managed1".into(),
                name: "Managed".into(),
                path: managed.clone(),
                enabled: true,
            }],
        )
        .unwrap();
        let added = add_unpacked(&data, &external).unwrap();
        assert_eq!(read_index(&data).unwrap().len(), 2);

        let (_, deleted_managed) = remove(&data, "managed1").unwrap().unwrap();
        assert!(deleted_managed);
        assert!(!managed.exists());

        let (_, deleted_external) = remove(&data, &added.id).unwrap().unwrap();
        assert!(!deleted_external);
        assert!(external.is_dir());
        assert!(external.join("manifest.json").is_file());
        assert!(read_index(&data).unwrap().is_empty());

        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn import_reads_only_default_profile_and_never_profile_1() {
        let root = temp_root("import");
        let chrome = root.join("User Data");
        let default_profile = chrome.join("Default");
        let school_profile = chrome.join("Profile 1");
        fs::create_dir_all(&default_profile).unwrap();
        fs::create_dir_all(&school_profile).unwrap();
        fs::write(
            chrome.join("Local State"),
            serde_json::to_vec(&json!({
                "profile": {
                    "info_cache": {
                        "Default": { "name": "Personal" },
                        "Profile 1": { "name": "School" }
                    }
                }
            }))
            .unwrap(),
        )
        .unwrap();

        let personal_id = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
        let school_id = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
        fs::write(
            default_profile.join("Preferences"),
            serde_json::to_vec(&json!({
                "extensions": {
                    "settings": {
                        personal_id: { "location": 1, "state": 1 }
                    }
                }
            }))
            .unwrap(),
        )
        .unwrap();
        write_ext(
            &default_profile
                .join("Extensions")
                .join(personal_id)
                .join("1.0_0"),
            "Personal Ext",
            "1.0",
        );

        fs::write(
            school_profile.join("Preferences"),
            serde_json::to_vec(&json!({
                "extensions": {
                    "settings": {
                        school_id: { "location": 1, "state": 1 }
                    }
                }
            }))
            .unwrap(),
        )
        .unwrap();
        write_ext(
            &school_profile
                .join("Extensions")
                .join(school_id)
                .join("1.0_0"),
            "School Ext",
            "1.0",
        );

        let data = root.join("inertial-data");
        let imported = import_default_chrome(&chrome, &data, &[]).unwrap();
        assert_eq!(imported.len(), 1);
        assert_eq!(imported[0].id, personal_id);
        let index = read_index(&data).unwrap();
        assert_eq!(index.len(), 1);
        assert_eq!(index[0].id, personal_id);
        assert!(!data.join("extensions").join(school_id).exists());

        fs::remove_dir_all(root).unwrap();
    }
}
