//! Updates: look for a newer release on GitHub, download its installer, check it against the
//! published SHA-256 and start it.
//!
//! Every release of github.com/nanaios/soundpeats-pc carries two assets, made by
//! `scripts/release.ps1`:
//! * `soundpeats-pc-setup-<version>.exe`: the Inno Setup installer (`installer/`)
//! * `soundpeats-pc-setup-<version>.exe.sha256`: its SHA-256 in hex, then the file name
//!
//! HTTP, JSON and hashing go through WinRT, so no extra crates are needed.

use std::fmt;
use std::path::{Path, PathBuf};
use std::process::Command;

use windows::Data::Json::JsonObject;
use windows::Foundation::Uri;
use windows::Security::Cryptography::Core::{HashAlgorithmNames, HashAlgorithmProvider};
use windows::Security::Cryptography::CryptographicBuffer;
use windows::Storage::Streams::{DataReader, IBuffer};
use windows::Web::Http::Filters::{HttpBaseProtocolFilter, HttpCacheReadBehavior};
use windows::Web::Http::{HttpClient, HttpStatusCode};
use windows::core::{HSTRING, h};

use crate::{Error, Result, err};

/// GitHub API address of the newest release (drafts and pre-releases are left out).
/// `SOUNDPEATS_UPDATE_URL` replaces it, for testing against another server.
const LATEST_URL: &str = "https://api.github.com/repos/nanaios/soundpeats-pc/releases/latest";
const ASSET_PREFIX: &str = "soundpeats-pc-setup-";

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version(pub u32, pub u32, pub u32);

impl Version {
    /// `1.2.3` or `v1.2.3`; a pre-release or build suffix (`-rc.1`, `+abc`) is ignored.
    pub fn parse(s: &str) -> Option<Version> {
        let s = s.trim().trim_start_matches(['v', 'V']);
        let core = s.split(['-', '+']).next()?;
        let mut parts = core.split('.').map(|p| p.parse::<u32>().ok());
        let v = Version(parts.next()??, parts.next()??, parts.next()??);
        parts.next().is_none().then_some(v)
    }

    /// The version of this program.
    pub fn current() -> Version {
        Version::parse(env!("CARGO_PKG_VERSION")).expect("package version is x.y.z")
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.0, self.1, self.2)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Release {
    pub version: Version,
    /// The release's page on GitHub (release notes).
    pub page_url: String,
    pub installer_name: String,
    pub installer_url: String,
    pub checksum_url: String,
}

/// The newest release if it is newer than this program. `None` when this program is up to
/// date or nothing has been released yet.
pub fn check() -> Result<Option<Release>> {
    Ok(latest()?.filter(|r| r.version > Version::current()))
}

/// The newest release, whatever its version; `None` if there is none.
pub fn latest() -> Result<Option<Release>> {
    let url = std::env::var("SOUNDPEATS_UPDATE_URL").unwrap_or_else(|_| LATEST_URL.to_string());
    let response = client()?.GetAsync(&uri(&url)?)?.join()?;
    let status = response.StatusCode()?;
    if status == HttpStatusCode::NotFound {
        return Ok(None);
    }
    if !response.IsSuccessStatusCode()? {
        return err(format!("GitHub answered HTTP {}", status.0));
    }
    let text = response.Content()?.ReadAsStringAsync()?.join()?;
    parse_release(&text.to_string()).map(Some)
}

/// Reads a release object of the GitHub REST API.
pub fn parse_release(json: &str) -> Result<Release> {
    let release = JsonObject::Parse(&HSTRING::from(json))?;
    let text = |o: &JsonObject, key: &str| -> Result<String> { Ok(o.GetNamedString(&HSTRING::from(key))?.to_string()) };
    let tag = text(&release, "tag_name")?;
    let Some(version) = Version::parse(&tag) else {
        return err(format!("the release tag {tag:?} is not a version"));
    };
    let (mut installer, mut checksums) = (None, Vec::new());
    let assets = release.GetNamedArray(h!("assets"))?;
    for i in 0..assets.Size()? {
        let asset = assets.GetObjectAt(i)?;
        let (name, url) = (text(&asset, "name")?, text(&asset, "browser_download_url")?);
        if !name.starts_with(ASSET_PREFIX) || !name.chars().all(|c| c.is_ascii_alphanumeric() || "._-".contains(c)) {
            continue;
        }
        if name.ends_with(".exe") {
            installer = Some((name, url));
        } else if name.ends_with(".exe.sha256") {
            checksums.push((name, url));
        }
    }
    let Some((installer_name, installer_url)) = installer else {
        return err(format!("release {tag} has no installer"));
    };
    let Some((_, checksum_url)) = checksums.into_iter().find(|(n, _)| *n == format!("{installer_name}.sha256")) else {
        return err(format!("release {tag} has no checksum for {installer_name}"));
    };
    Ok(Release { version, page_url: text(&release, "html_url")?, installer_name, installer_url, checksum_url })
}

/// The hash in a `.sha256` file: 64 hex digits, optionally followed by the file name.
pub fn parse_checksum(text: &str) -> Option<String> {
    let hash = text.split_whitespace().next()?;
    (hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit())).then(|| hash.to_ascii_lowercase())
}

/// Downloads the installer into the temp folder and checks it against the published SHA-256.
pub fn download(release: &Release) -> Result<PathBuf> {
    let client = client()?;
    let sums = client.GetStringAsync(&uri(&release.checksum_url)?)?.join()?.to_string();
    let Some(expected) = parse_checksum(&sums) else {
        return err("the checksum file could not be read");
    };
    let data = client.GetBufferAsync(&uri(&release.installer_url)?)?.join()?;
    if sha256_hex(&data)? != expected {
        return err("the downloaded installer does not match its published SHA-256");
    }
    let path = std::env::temp_dir().join(&release.installer_name);
    std::fs::write(&path, to_vec(&data)?).map_err(|e| Error::Msg(format!("{}: {e}", path.display())))?;
    Ok(path)
}

/// Starts the installer without questions: it shows its progress, replaces the installed copy
/// and starts the app again. The caller should exit right after, so its exe can be replaced.
/// The installer's log goes to `%TEMP%\soundpeats-pc-update.log`.
pub fn launch_installer(installer: &Path) -> Result<()> {
    let log = std::env::temp_dir().join("soundpeats-pc-update.log");
    Command::new(installer)
        .args(["/SILENT", "/SUPPRESSMSGBOXES", "/NORESTART", "/CLOSEAPPLICATIONS"])
        .arg(format!("/LOG={}", log.display()))
        .spawn()
        .map_err(|e| Error::Msg(format!("{}: {e}", installer.display())))?;
    Ok(())
}

fn client() -> Result<HttpClient> {
    let filter = HttpBaseProtocolFilter::new()?;
    // Always ask the server: a cached answer could hide a new release.
    filter.CacheControl()?.SetReadBehavior(HttpCacheReadBehavior::MostRecent)?;
    let client = HttpClient::Create(&filter)?;
    // The GitHub API refuses requests without a User-Agent.
    let agent = HSTRING::from(concat!("soundpeats-pc/", env!("CARGO_PKG_VERSION")));
    client.DefaultRequestHeaders()?.TryAppendWithoutValidation(h!("User-Agent"), &agent)?;
    Ok(client)
}

fn uri(url: &str) -> Result<Uri> {
    Ok(Uri::CreateUri(&HSTRING::from(url))?)
}

fn sha256_hex(data: &IBuffer) -> Result<String> {
    let sha = HashAlgorithmProvider::OpenAlgorithm(&HashAlgorithmNames::Sha256()?)?;
    Ok(CryptographicBuffer::EncodeToHexString(&sha.HashData(data)?)?.to_string().to_ascii_lowercase())
}

fn to_vec(data: &IBuffer) -> Result<Vec<u8>> {
    let mut bytes = vec![0; data.Length()? as usize];
    DataReader::FromBuffer(data)?.ReadBytes(&mut bytes)?;
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions() {
        assert_eq!(Version::parse("v1.2.3"), Some(Version(1, 2, 3)));
        assert_eq!(Version::parse("0.10.0-rc.1"), Some(Version(0, 10, 0)));
        assert_eq!(Version::parse("1.2"), None);
        assert_eq!(Version::parse("1.2.3.4"), None);
        assert_eq!(Version::parse("latest"), None);
        assert!(Version(0, 10, 0) > Version(0, 9, 9));
        assert!(Version(1, 0, 0) > Version(0, 99, 99));
        assert_eq!(Version(0, 2, 0).to_string(), "0.2.0");
    }

    #[test]
    fn checksums() {
        let hash = "AB".repeat(32);
        assert_eq!(parse_checksum(&format!("{hash}  soundpeats-pc-setup-0.2.0.exe\r\n")), Some("ab".repeat(32)));
        assert_eq!(parse_checksum(&hash), Some("ab".repeat(32)));
        assert_eq!(parse_checksum("abc"), None);
        assert_eq!(parse_checksum(""), None);
    }

    #[test]
    fn release_json() {
        let json = r#"{
            "tag_name": "v0.2.0",
            "html_url": "https://github.com/nanaios/soundpeats-pc/releases/tag/v0.2.0",
            "assets": [
                {"name": "soundpeats-pc-setup-0.2.0.exe.sha256", "browser_download_url": "https://example.test/sum"},
                {"name": "other.zip", "browser_download_url": "https://example.test/zip"},
                {"name": "soundpeats-pc-setup-0.2.0.exe", "browser_download_url": "https://example.test/exe"}
            ]
        }"#;
        let r = parse_release(json).unwrap();
        assert_eq!(r.version, Version(0, 2, 0));
        assert_eq!(r.installer_name, "soundpeats-pc-setup-0.2.0.exe");
        assert_eq!(r.installer_url, "https://example.test/exe");
        assert_eq!(r.checksum_url, "https://example.test/sum");

        let no_sum = json.replace("0.2.0.exe.sha256", "0.1.0.exe.sha256");
        assert!(parse_release(&no_sum).is_err());
        let bad_name = json.replace("\"soundpeats-pc-setup-0.2.0.exe\"", "\"soundpeats-pc-setup-0.2.0 (1).exe\"");
        assert!(parse_release(&bad_name).is_err());
    }
}
