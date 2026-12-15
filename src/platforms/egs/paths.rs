use std::path::PathBuf;

#[derive(Default, Clone, Debug)]
pub struct EpicPaths {
    pub(crate) launcher_path: PathBuf,
    pub(crate) compat_folder_path: Option<PathBuf>,
    pub(crate) manifest_folder_path: Option<PathBuf>,
    pub(crate) installations_jsonl_path: Option<PathBuf>,
    pub(crate) catalog_cache_path: Option<PathBuf>,
}

pub fn get_locations() -> Option<EpicPaths> {
    #[cfg(target_family = "unix")]
    {
        unix::get_locations()
    }
    #[cfg(target_os = "windows")]
    {
        windows::get_locations()
    }
}

#[cfg(target_family = "unix")]
mod unix {
    use super::EpicPaths;
    use std::path::Path;

    pub fn get_locations() -> Option<EpicPaths> {
        if let Ok(home) = std::env::var("HOME") {
            let compat_folder_path = Path::new(&home)
                .join(".steam")
                .join("steam")
                .join("steamapps")
                .join("compatdata");

            if let Ok(compat_folder) = std::fs::read_dir(compat_folder_path) {
                for dir in compat_folder.flatten() {
                    let binary_path = dir
                        .path()
                        .join("pfx")
                        .join("drive_c")
                        .join("Program Files (x86)")
                        .join("Epic Games")
                        .join("Launcher")
                        .join("Portal")
                        .join("Binaries");
                    if binary_path.exists() {
                        let launcher_path = if binary_path
                            .join("Win32")
                            .join("EpicGamesLauncher.exe")
                            .exists()
                        {
                            binary_path.join("Win32").join("EpicGamesLauncher.exe")
                        } else {
                            binary_path.join("Win64").join("EpicGamesLauncher.exe")
                        };
                        if launcher_path.exists() {
                            //We found a launcher, lets find the manifests

                            let manifest_folder_path = dir
                                .path()
                                .join("pfx")
                                .join("drive_c")
                                .join("ProgramData")
                                .join("Epic")
                                .join("EpicGamesLauncher")
                                .join("Data")
                                .join("Manifests");
                            if manifest_folder_path.exists() {
                                //We found all we need
                                return Some(EpicPaths {
                                    launcher_path,
                                    compat_folder_path: Some(dir.path()),
                                    manifest_folder_path: Some(manifest_folder_path),
                                    installations_jsonl_path: None,
                                    catalog_cache_path: None,
                                });
                            }
                        }
                    }
                }
            }
        }
        None
    }
}

#[cfg(target_os = "windows")]
mod windows {
    use super::EpicPaths;
    use std::{
        env,
        path::{Path, PathBuf},
    };
    use winreg::{enums::*, RegKey};

    fn read_app_data_path(root: &RegKey, subkey: &str) -> Option<PathBuf> {
        let key = root.open_subkey(subkey).ok()?;
        let path_string: String = key.get_value("AppDataPath").ok()?;
        let path = PathBuf::from(path_string);
        path.exists().then_some(path)
    }

    fn candidate_app_data_dirs() -> Vec<PathBuf> {
        let mut dirs = Vec::new();
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);

        if let Some(p) = read_app_data_path(&hkcu, "SOFTWARE\\Epic Games\\EpicGamesLauncher") {
            dirs.push(p);
        }
        if let Ok(local_app_data) = env::var("LOCALAPPDATA") {
            let p = Path::new(&local_app_data).join("com.epicgames.eglv2");
            if p.exists() && !dirs.contains(&p) {
                dirs.push(p);
            }
        }
        if let Some(p) = read_app_data_path(
            &hklm,
            "SOFTWARE\\WOW6432Node\\Epic Games\\EpicGamesLauncher",
        ) {
            if !dirs.contains(&p) {
                dirs.push(p);
            }
        }
        let system_drive = env::var("SYSTEMDRIVE").unwrap_or_else(|_| String::from("C:"));
        let legacy_default = Path::new(&format!("{}\\", system_drive))
            .join("ProgramData")
            .join("Epic")
            .join("EpicGamesLauncher")
            .join("Data");
        if legacy_default.exists() && !dirs.contains(&legacy_default) {
            dirs.push(legacy_default);
        }
        dirs
    }

    pub(super) fn extract_exe_path(command: &str) -> Option<PathBuf> {
        let trimmed = command.trim();
        let exe_str = if let Some(rest) = trimmed.strip_prefix('"') {
            rest.split('"').next()?
        } else {
            trimmed.split_whitespace().next()?
        };
        if exe_str.is_empty() {
            return None;
        }
        Some(PathBuf::from(exe_str))
    }

    fn launcher_from_command_key(root: &RegKey, subkey: &str) -> Option<PathBuf> {
        let key = root.open_subkey(subkey).ok()?;
        let value: String = key.get_value("").ok()?;
        extract_exe_path(&value).filter(|p| p.exists())
    }

    fn find_launcher_location() -> Option<PathBuf> {
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
        let command_subkey = "SOFTWARE\\Classes\\com.epicgames.launcher\\shell\\open\\command";

        if let Some(p) = launcher_from_command_key(&hkcu, command_subkey) {
            return Some(p);
        }
        if let Some(p) = launcher_from_command_key(&hklm, command_subkey) {
            return Some(p);
        }

        if let Ok(local_app_data) = env::var("LOCALAPPDATA") {
            let p = Path::new(&local_app_data)
                .join("Epic Games")
                .join("Launcher")
                .join("EpicGamesLauncher.exe");
            if p.exists() {
                return Some(p);
            }
        }

        let system_drive = env::var("SYSTEMDRIVE").unwrap_or_else(|_| String::from("C:"));
        let legacy_default = Path::new(&format!("{}\\", system_drive))
            .join("Program Files (x86)")
            .join("Epic Games")
            .join("Launcher")
            .join("Portal")
            .join("Binaries")
            .join("Win64")
            .join("EpicGamesLauncher.exe");
        legacy_default.exists().then_some(legacy_default)
    }

    pub fn get_locations() -> Option<EpicPaths> {
        let launcher_path = find_launcher_location()?;

        let mut manifest_folder_path = None;
        let mut installations_jsonl_path = None;
        let mut catalog_cache_path = None;

        for dir in candidate_app_data_dirs() {
            if installations_jsonl_path.is_none() {
                let jsonl = dir.join("installations.jsonl");
                if jsonl.exists() {
                    installations_jsonl_path = Some(jsonl);
                    let cache = dir.join("cache").join("prod").join("catalog-cache.json");
                    if cache.exists() {
                        catalog_cache_path = Some(cache);
                    }
                }
            }
            if manifest_folder_path.is_none() {
                let manifests = dir.join("Manifests");
                if manifests.exists() {
                    manifest_folder_path = Some(manifests);
                }
            }
        }

        if installations_jsonl_path.is_some() || manifest_folder_path.is_some() {
            Some(EpicPaths {
                launcher_path,
                compat_folder_path: None,
                manifest_folder_path,
                installations_jsonl_path,
                catalog_cache_path,
            })
        } else {
            None
        }
    }

    #[cfg(test)]
    mod tests {
        use super::extract_exe_path;
        use std::path::PathBuf;

        #[test]
        fn extracts_quoted_exe_with_quoted_arg() {
            let cmd =
                r#""C:\Users\user\AppData\Local\Epic Games\Launcher\EpicGamesLauncher.exe" "%1""#;
            assert_eq!(
                extract_exe_path(cmd),
                Some(PathBuf::from(
                    r"C:\Users\user\AppData\Local\Epic Games\Launcher\EpicGamesLauncher.exe"
                ))
            );
        }

        #[test]
        fn extracts_quoted_exe_with_unquoted_arg() {
            let cmd = r#""C:\Program Files (x86)\Epic Games\Launcher\Portal\Binaries\Win64\EpicGamesLauncher.exe" %1"#;
            assert_eq!(
                extract_exe_path(cmd),
                Some(PathBuf::from(
                    r"C:\Program Files (x86)\Epic Games\Launcher\Portal\Binaries\Win64\EpicGamesLauncher.exe"
                ))
            );
        }
    }
}
