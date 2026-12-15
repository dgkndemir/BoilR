use super::settings::EpicGamesLauncherSettings;
use super::ManifestItem;

use serde::Deserialize;
use std::collections::{HashMap, HashSet};
use std::fs::{DirEntry, File};
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct InstallationRecord {
    installation_id: String,
    complete: bool,
    dir: String,
    namespace: String,
    item_id: String,
    artifact_id: String,
    #[serde(default)]
    launch_executable: String,
    #[serde(default)]
    parent_installation_id: Option<String>,
}

#[derive(Deserialize)]
struct CatalogCache {
    #[serde(default)]
    items: HashMap<String, CatalogCacheEntry>,
}

#[derive(Deserialize)]
struct CatalogCacheEntry {
    item: Option<CatalogItem>,
}

#[derive(Deserialize)]
struct CatalogItem {
    title: Option<String>,
}

pub(crate) fn get_egs_manifests(
    settings: &EpicGamesLauncherSettings,
) -> eyre::Result<Vec<ManifestItem>> {
    let locations =
        super::get_locations().ok_or_else(|| eyre::format_err!("Manifests not found"))?;

    let mut manifests = Vec::new();
    let mut last_error = None;

    if let Some(installations_path) = locations.installations_jsonl_path.as_ref() {
        let titles = locations
            .catalog_cache_path
            .as_deref()
            .map(load_catalog_titles)
            .unwrap_or_default();

        match read_installations_jsonl(installations_path, &titles) {
            Ok(items) => manifests.extend(items),
            Err(err) => last_error = Some(err),
        }
    }

    if let Some(manifest_dir_path) = locations.manifest_folder_path.as_ref() {
        match std::fs::read_dir(manifest_dir_path) {
            Ok(manifest_dir) => {
                let items = manifest_dir
                    .filter_map(|dir| dir.ok())
                    .filter_map(|dir| get_manifest_item(dir, locations.compat_folder_path.clone()));
                manifests.extend(items);
            }
            Err(err) => {
                last_error = Some(eyre::format_err!(
                    "Could not read dir at: {:?} error: {:?}",
                    manifest_dir_path,
                    err
                ));
            }
        }
    }

    if manifests.is_empty() {
        if let Some(err) = last_error {
            return Err(err);
        }
    }

    manifests.retain(|m| is_game_installed(m) && is_game_launchable(m));
    manifests.sort_by_key(|m| m.dedupe_key());
    manifests.dedup_by_key(|m| m.dedupe_key());
    for manifest in &mut manifests {
        manifest.launcher_path = Some(locations.launcher_path.clone());
        manifest.compat_folder = locations.compat_folder_path.clone();
        if settings.safe_launch.contains(&manifest.display_name)
            || settings.safe_launch.contains(&manifest.get_key())
        {
            manifest.safe_launch = true;
        }
    }

    Ok(manifests)
}

fn load_catalog_titles(path: &Path) -> HashMap<String, String> {
    let Ok(file) = File::open(path) else {
        return HashMap::new();
    };
    let reader = BufReader::new(file);
    let Ok(cache) = serde_json::from_reader::<_, CatalogCache>(reader) else {
        return HashMap::new();
    };
    cache
        .items
        .into_iter()
        .filter_map(|(id, entry)| {
            let title = entry.item?.title?.trim().to_string();
            (!title.is_empty()).then_some((id, title))
        })
        .collect()
}

fn read_installations_jsonl(
    path: &Path,
    titles: &HashMap<String, String>,
) -> eyre::Result<Vec<ManifestItem>> {
    let file = File::open(path).map_err(|err| {
        eyre::format_err!(
            "Could not read installations at: {:?} error: {:?}",
            path,
            err
        )
    })?;
    Ok(parse_installations_reader(BufReader::new(file), titles))
}

fn parse_installations_reader<R: BufRead>(
    reader: R,
    titles: &HashMap<String, String>,
) -> Vec<ManifestItem> {
    // installations.jsonl is append-only: later records for the same installationId supersede earlier ones.
    let mut latest_by_id: HashMap<String, InstallationRecord> = HashMap::new();
    let mut order: Vec<String> = Vec::new();

    for line in reader.lines().map_while(Result::ok) {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Ok(record) = serde_json::from_str::<InstallationRecord>(trimmed) {
            if !latest_by_id.contains_key(&record.installation_id) {
                order.push(record.installation_id.clone());
            }
            latest_by_id.insert(record.installation_id.clone(), record);
        }
    }

    let dlc_parents: HashSet<String> = latest_by_id
        .values()
        .filter(|r| r.complete)
        .filter_map(|r| r.parent_installation_id.clone())
        .collect();

    order
        .into_iter()
        .filter_map(|id| latest_by_id.remove(&id))
        .filter(|r| {
            r.complete && r.parent_installation_id.is_none() && !r.launch_executable.is_empty()
        })
        .map(|r| {
            let display_name = titles
                .get(&r.item_id)
                .cloned()
                .or_else(|| {
                    r.dir
                        .trim_end_matches(['/', '\\'])
                        .rsplit(['/', '\\'])
                        .next()
                        .map(str::to_string)
                })
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| r.artifact_id.clone());

            let expected_dlc = dlc_parents
                .contains(&r.installation_id)
                .then(|| HashMap::from([(String::from("dlc"), true)]));

            ManifestItem {
                launch_executable: r.launch_executable,
                manifest_location: r.dir.clone(),
                display_name,
                install_location: r.dir,
                app_name: r.artifact_id,
                catalog_namespace: r.namespace,
                catalog_item_id: r.item_id,
                is_managed: false,
                expected_dlc,
                safe_launch: false,
                launcher_path: None,
                compat_folder: None,
            }
        })
        .collect()
}

fn is_game_installed(manifest: &ManifestItem) -> bool {
    Path::new(manifest.manifest_location.as_str()).exists()
}

fn is_game_launchable(manifest: &ManifestItem) -> bool {
    (!manifest.launch_executable.is_empty()) || (manifest.is_managed)
}

fn get_manifest_item(dir_entry: DirEntry, _path: Option<PathBuf>) -> Option<ManifestItem> {
    if let Some(extension) = dir_entry.path().extension() {
        if extension.eq("item") {
            if let Ok(file) = File::open(dir_entry.path()) {
                let reader = BufReader::new(file);

                #[cfg(target_family = "unix")]
                {
                    if let Ok(mut item) = serde_json::from_reader::<_, ManifestItem>(reader) {
                        if let Some(compat_folder) = _path {
                            item.manifest_location =
                                replace_with_dosdevices(&compat_folder, &item.manifest_location);
                            item.install_location =
                                replace_with_dosdevices(&compat_folder, &item.install_location);
                            return Some(item);
                        }
                    }
                }

                #[cfg(not(target_family = "unix"))]
                return serde_json::from_reader::<_, ManifestItem>(reader).ok();
            }
        }
    }
    None
}

#[cfg(target_family = "unix")]
fn replace_with_dosdevices(compat_folder: &Path, location: &str) -> String {
    let drive = location.get(0..2).map(|drive| drive.to_lowercase());
    let rest_path = location.get(3..).map(|rest| rest.replace('\\', "/"));
    if let (Some(drive), Some(rest_path)) = (drive, rest_path) {
        let path_buf = compat_folder
            .join("pfx")
            .join("dosdevices")
            .join(drive)
            .join(rest_path);
        path_buf.to_string_lossy().to_string()
    } else {
        location.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn parses_installations_jsonl_and_resolves_titles_and_dlc() {
        let jsonl = r#"{"version":1,"writtenAt":"2026-12-15T00:01:10Z","entries":4}
{"installationId":"GAME1","complete":false,"dir":"D:\\Games\\ExampleOne","platform":"Windows","namespace":"ns1","itemId":"item1","artifactId":"art1","launchExecutable":"game1.exe"}
{"installationId":"GAME1","complete":true,"dir":"D:\\Games\\ExampleOne","platform":"Windows","namespace":"ns1","itemId":"item1","artifactId":"art1","launchExecutable":"game1.exe"}
{"installationId":"DLC1","complete":true,"dir":"D:\\Games\\ExampleOne","platform":"Windows","namespace":"ns1","itemId":"dlc_item","artifactId":"dlc_art","parentInstallationId":"GAME1","launchExecutable":""}
{"installationId":"GAME2","complete":true,"dir":"D:\\Games\\GameTwo","platform":"Windows","namespace":"ns2","itemId":"item2","artifactId":"art2","launchExecutable":"game2.exe"}
{"installationId":"INCOMPLETE","complete":false,"dir":"D:\\Games\\Pending","platform":"Windows","namespace":"ns3","itemId":"item3","artifactId":"art3","launchExecutable":"pending.exe"}
"#;

        let titles = HashMap::from([(String::from("item1"), String::from("Example Game One"))]);
        let items = parse_installations_reader(Cursor::new(jsonl), &titles);

        assert_eq!(items.len(), 2);
        if let [first, second] = items.as_slice() {
            assert_eq!(first.display_name, "Example Game One");
            assert_eq!(first.launch_executable, "game1.exe");
            assert!(first.expected_dlc.is_some());

            assert_eq!(second.display_name, "GameTwo");
            assert_eq!(second.launch_executable, "game2.exe");
            assert!(second.expected_dlc.is_none());
        }
    }
}
