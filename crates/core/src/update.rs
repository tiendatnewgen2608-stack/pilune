//! Bản mới của Pilune: đọc thông tin bản phát hành trên GitHub và trạng thái để Cài đặt hiện.

use crate::{t, tf};

pub const LATEST: &str = "https://api.github.com/repos/tiendatnewgen2608-stack/pilune/releases/latest";
const DOWNLOADS: &str = "https://github.com/tiendatnewgen2608-stack/pilune/releases/download/";
const ASSET: &str = "Pilune-Setup.exe";
/// Bộ cài hiện khoảng 26 MB. Lớn hơn mức này là có gì đó sai.
const MAX_SIZE: u64 = 200 << 20;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Update {
    /// Chưa hỏi lần nào.
    #[default]
    Idle,
    /// Chạy từ một thư mục khác nơi cài, nên không tự thay mình được.
    NotInstalled,
    Checking,
    /// Đang dùng bản mới nhất.
    Latest,
    /// Chưa có bản phát hành nào.
    NoRelease,
    Getting { version: String, percent: u8 },
    /// Đã tải và kiểm tra xong, chờ mở lại.
    Ready(String),
    Failed(String),
}

impl Update {
    pub fn text(&self) -> String {
        match self {
            Self::Idle => t!("Tải ở nền, cài khi mở Pilune lần sau", "Downloads in the background, installs next time Pilune opens").into(),
            Self::NotInstalled => t!("Bản này chạy trực tiếp. Hãy cài bằng Pilune-Setup.exe để tự cập nhật", "This copy is not installed. Use Pilune-Setup.exe to get updates").into(),
            Self::Checking => t!("Đang tìm bản mới…", "Checking for updates…").into(),
            Self::Latest => t!("Bạn đang dùng bản mới nhất", "You have the latest version").into(),
            Self::NoRelease => t!("Chưa có bản phát hành nào", "No release has been published yet").into(),
            Self::Getting { version, percent } => tf!("Đang tải bản {version}, {percent}%", "Downloading version {version}, {percent}%"),
            Self::Ready(version) => tf!("Bản {version} đã tải xong", "Version {version} is ready to install"),
            Self::Failed(why) => tf!("Chưa cập nhật được: {why}", "Update failed: {why}"),
        }
    }

    pub fn busy(&self) -> bool {
        matches!(self, Self::Checking | Self::Getting { .. })
    }
}

/// Câu báo trên pill. `shell` so lại đúng câu này để bấm vào thì mở trang Giới thiệu.
pub fn ready_notice(version: &str) -> String {
    tf!("Có Pilune {version}, bấm để cập nhật", "Pilune {version} is ready. Click to update")
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Release {
    pub version: String,
    pub url: String,
    pub size: u64,
    /// SHA-256 dạng hex chữ thường, do GitHub tính khi nhận file.
    pub sha256: String,
}

/// `v1.2.3` hoặc `1.2.3`. Bản thử (`1.2.3-beta`) không được tự cài nên coi như không đọc được.
fn numbers(version: &str) -> Option<[u32; 3]> {
    let mut parts = version.strip_prefix('v').unwrap_or(version).split('.');
    let mut next = || parts.next().filter(|p| p.bytes().all(|b| b.is_ascii_digit()))?.parse().ok();
    let out = [next()?, next()?, next()?];
    parts.next().is_none().then_some(out)
}

pub fn newer(version: &str, than: &str) -> bool {
    matches!((numbers(version), numbers(than)), (Some(a), Some(b)) if a > b)
}

/// Đọc câu trả lời của [`LATEST`]. Chỉ nhận bộ cài nằm trong đúng kho của Pilune và có mã kiểm tra.
pub fn parse(json: &[u8]) -> Option<Release> {
    let v: serde_json::Value = serde_json::from_slice(json).ok()?;
    let version = numbers(v["tag_name"].as_str()?)?.map(|n| n.to_string()).join(".");
    let asset = v["assets"].as_array()?.iter().find(|a| a["name"] == ASSET)?;
    let url = asset["browser_download_url"].as_str().filter(|u| u.starts_with(DOWNLOADS))?;
    let size = asset["size"].as_u64().filter(|n| (1..=MAX_SIZE).contains(n))?;
    let sha256 = asset["digest"].as_str()?.strip_prefix("sha256:")?.to_ascii_lowercase();
    (sha256.len() == 64 && sha256.bytes().all(|b| b.is_ascii_hexdigit()))
        .then(|| Release { version, url: url.into(), size, sha256 })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_compare_as_numbers() {
        assert!(newer("0.10.0", "0.9.9"));
        assert!(newer("v1.0.0", "0.9.9"));
        for not in ["0.1.0", "0.0.9", "0.2.0-beta", "0.2", "0.2.0.1", "", "+1.0.0"] {
            assert!(!newer(not, "0.1.0"), "{not}");
        }
    }

    #[test]
    fn only_a_checked_installer_from_this_repo_is_accepted() {
        let sha = "ab".repeat(32);
        let reply = |tag: &str, name: &str, url: &str, size: u64, digest: &str| {
            serde_json::json!({ "tag_name": tag, "assets": [
                { "name": "source.zip" },
                { "name": name, "browser_download_url": url, "size": size, "digest": digest },
            ]})
            .to_string()
        };
        let good = format!("{DOWNLOADS}v0.2.0/{ASSET}");
        let digest = format!("sha256:{sha}");
        assert_eq!(
            parse(reply("v0.2.0", ASSET, &good, 9, &digest).as_bytes()),
            Some(Release { version: "0.2.0".into(), url: good.clone(), size: 9, sha256: sha })
        );
        for bad in [
            reply("v0.2.0", ASSET, "https://example.com/Pilune-Setup.exe", 9, &digest),
            reply("v0.2.0", "other.exe", &good, 9, &digest),
            reply("v0.2.0", ASSET, &good, 0, &digest),
            reply("v0.2.0", ASSET, &good, MAX_SIZE + 1, &digest),
            reply("v0.2.0", ASSET, &good, 9, "sha256:12"),
            reply("new-version", ASSET, &good, 9, &digest),
            "{}".into(),
            "không phải json".into(),
        ] {
            assert_eq!(parse(bad.as_bytes()), None, "{bad}");
        }
    }
}
