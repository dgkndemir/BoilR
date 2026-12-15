use serde::Deserialize;
use std::time::Duration;

const LATEST_RELEASE_URL: &str = "https://api.github.com/repos/dgkndemir/BoilR/releases/latest";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateStatus {
    UpToDate { latest_tag: String },
    UpdateAvailable { latest_tag: String, url: String },
}

#[derive(Deserialize)]
struct GitHubRelease {
    tag_name: String,
    html_url: String,
}

fn parse_version_parts(raw: &str) -> Option<Vec<u64>> {
    let cleaned = raw.trim().trim_start_matches(['v', 'V', '.']);
    if cleaned.is_empty() {
        return None;
    }
    cleaned
        .split('.')
        .map(|part| part.parse::<u64>().ok())
        .collect()
}

pub fn is_newer_version(current: &str, latest_tag: &str) -> bool {
    let (Some(cur), Some(lat)) = (
        parse_version_parts(current),
        parse_version_parts(latest_tag),
    ) else {
        return false;
    };
    let max_len = cur.len().max(lat.len());
    for i in 0..max_len {
        let c = cur.get(i).copied().unwrap_or(0);
        let l = lat.get(i).copied().unwrap_or(0);
        if l != c {
            return l > c;
        }
    }
    false
}

pub async fn check_for_updates(current_version: &str) -> Result<UpdateStatus, String> {
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(10))
        .build()
        .map_err(|e| e.to_string())?;

    let response = client
        .get(LATEST_RELEASE_URL)
        .header("User-Agent", "BoilR")
        .send()
        .await
        .map_err(|e| e.to_string())?;

    if !response.status().is_success() {
        return Err(format!("HTTP {}", response.status()));
    }

    let release: GitHubRelease = response.json().await.map_err(|e| e.to_string())?;
    if is_newer_version(current_version, &release.tag_name) {
        Ok(UpdateStatus::UpdateAvailable {
            latest_tag: release.tag_name,
            url: release.html_url,
        })
    } else {
        Ok(UpdateStatus::UpToDate {
            latest_tag: release.tag_name,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::is_newer_version;

    #[test]
    fn compares_v_dot_tags_and_semver() {
        assert!(!is_newer_version("1.11.1", "v.1.11.1"));
        assert!(!is_newer_version("1.11.1", "v1.11.0"));
        assert!(is_newer_version("1.11.1", "v.1.11.2"));
        assert!(is_newer_version("1.11.1", "v.1.12.0"));
        assert!(is_newer_version("1.11.1", "v2.0.0"));
        assert!(!is_newer_version("1.11.1", "invalid"));
    }
}
