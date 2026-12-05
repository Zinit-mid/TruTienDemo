use crate::jobs::{self, Control};
use anyhow::{bail, ensure, Context, Result};
use semver::Version;
use serde::Deserialize;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::time::Duration;
use ureq::{
    http::{header, StatusCode, Uri},
    tls::{RootCerts, TlsConfig, TlsProvider},
    Agent, Proxy,
};

#[cfg(test)]
mod tests;
#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::install;

pub const RELEASES_PAGE: &str = "https://github.com/Zinit-mid/TruTienDemo/releases";
const LATEST_RELEASE: &str = "https://api.github.com/repos/Zinit-mid/TruTienDemo/releases/latest";
const USER_AGENT: &str = concat!("Game-Asset-Studio/", env!("CARGO_PKG_VERSION"));
const MAX_METADATA_BYTES: u64 = 1024 * 1024;
const MAX_PACKAGE_BYTES: u64 = 128 * 1024 * 1024;

#[derive(Clone, Debug)]
pub struct Release {
    version: Version,
    notes: String,
    installer: Option<Package>,
    portable: Option<Package>,
}

#[derive(Clone, Debug)]
pub struct Package {
    kind: PackageKind,
    bytes: u64,
    filename: String,
    url: String,
    sha256: String,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PackageKind {
    Installer,
    Portable,
}

impl Package {
    pub fn kind(&self) -> PackageKind {
        self.kind
    }

    pub fn bytes(&self) -> u64 {
        self.bytes
    }
}

impl Release {
    pub fn version(&self) -> &Version {
        &self.version
    }

    pub fn notes(&self) -> &str {
        &self.notes
    }

    pub fn installer(&self) -> Option<&Package> {
        self.installer.as_ref()
    }

    pub fn portable(&self) -> Option<&Package> {
        self.portable.as_ref()
    }

    pub fn page(&self) -> String {
        format!("{RELEASES_PAGE}/tag/v{}", self.version)
    }
}

#[derive(Deserialize)]
struct Metadata {
    tag_name: String,
    draft: bool,
    prerelease: bool,
    body: Option<String>,
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    state: String,
    size: u64,
    browser_download_url: String,
    digest: Option<String>,
}

pub fn check(current: &str) -> Result<Option<Release>> {
    let current = Version::parse(current).context("Số phiên bản hiện tại không hợp lệ")?;
    let url: Uri = LATEST_RELEASE.parse()?;
    let response = agent(30, &url)
        .get(url)
        .header(header::USER_AGENT, USER_AGENT)
        .header(header::ACCEPT, "application/vnd.github+json")
        .header("X-GitHub-Api-Version", "2022-11-28")
        .call()
        .context("Không kết nối được đến GitHub")?;
    match response.status() {
        StatusCode::OK => (),
        StatusCode::FORBIDDEN | StatusCode::TOO_MANY_REQUESTS => {
            bail!("GitHub đang giới hạn số lượt kiểm tra. Vui lòng thử lại sau")
        }
        status => bail!("GitHub trả về mã HTTP {}", status.as_u16()),
    }
    let mut data = Vec::new();
    response
        .into_body()
        .into_reader()
        .take(MAX_METADATA_BYTES + 1)
        .read_to_end(&mut data)?;
    ensure!(
        data.len() as u64 <= MAX_METADATA_BYTES,
        "Thông tin phát hành vượt 1 MiB"
    );
    parse_release(&data, &current)
}

fn parse_release(data: &[u8], current: &Version) -> Result<Option<Release>> {
    let metadata: Metadata =
        serde_json::from_slice(data).context("Thông tin phát hành không hợp lệ")?;
    if metadata.draft || metadata.prerelease {
        return Ok(None);
    }
    let number = metadata
        .tag_name
        .strip_prefix('v')
        .context("Thiếu tiền tố phiên bản")?;
    let version = Version::parse(number).context("Số phiên bản GitHub không hợp lệ")?;
    ensure!(
        version.pre.is_empty() && version.build.is_empty() && version.to_string() == number,
        "Bản phát hành có số phiên bản không hợp lệ"
    );
    if &version <= current {
        return Ok(None);
    }
    let installer = package(&metadata, &version, PackageKind::Installer)?;
    let portable = package(&metadata, &version, PackageKind::Portable)?;
    ensure!(
        installer.is_some() || portable.is_some(),
        "Chưa có gói cập nhật Windows x64"
    );
    Ok(Some(Release {
        version,
        notes: metadata
            .body
            .unwrap_or_default()
            .chars()
            .take(4_000)
            .collect(),
        installer,
        portable,
    }))
}

fn package(metadata: &Metadata, version: &Version, kind: PackageKind) -> Result<Option<Package>> {
    let filename = match kind {
        PackageKind::Installer => format!("Game-Asset-Studio-{version}-Windows-x64.msi"),
        PackageKind::Portable => format!("Game-Asset-Studio-{version}-Windows-x64.zip"),
    };
    let mut assets = metadata
        .assets
        .iter()
        .filter(|asset| asset.name == filename);
    let Some(asset) = assets.next() else {
        return Ok(None);
    };
    ensure!(
        assets.next().is_none() && asset.state == "uploaded",
        "Gói cập nhật Windows x64 chưa sẵn sàng"
    );
    ensure!(
        (1..=MAX_PACKAGE_BYTES).contains(&asset.size),
        "Kích thước gói cập nhật không hợp lệ"
    );
    let url = format!("{RELEASES_PAGE}/download/{}/{filename}", metadata.tag_name);
    ensure!(
        asset.browser_download_url == url,
        "Đường dẫn gói cập nhật không khớp bản phát hành"
    );
    let sha256 = asset
        .digest
        .as_deref()
        .and_then(|value| value.strip_prefix("sha256:"))
        .filter(|value| value.len() == 64 && value.bytes().all(|byte| byte.is_ascii_hexdigit()))
        .context("Gói cập nhật chưa có SHA-256 hợp lệ")?
        .to_ascii_lowercase();
    Ok(Some(Package {
        kind,
        bytes: asset.size,
        filename,
        url,
        sha256,
    }))
}

pub fn download(package: &Package, directory: &Path) -> Result<PathBuf> {
    ensure!(directory.is_dir(), "Thư mục lưu gói cập nhật không tồn tại");
    let mut url: Uri = package.url.parse()?;
    for _ in 0..5 {
        let response = agent(150, &url)
            .get(url.clone())
            .header(header::USER_AGENT, USER_AGENT)
            .call()
            .context("Không tải được gói cập nhật từ GitHub")?;
        match response.status() {
            StatusCode::OK => {
                return save_package(package, directory, response.into_body().into_reader())
            }
            StatusCode::MOVED_PERMANENTLY
            | StatusCode::FOUND
            | StatusCode::SEE_OTHER
            | StatusCode::TEMPORARY_REDIRECT
            | StatusCode::PERMANENT_REDIRECT => {
                let location = response
                    .headers()
                    .get(header::LOCATION)
                    .context("GitHub thiếu đường dẫn tải")?
                    .to_str()?;
                url = download_redirect(location)?;
            }
            status => bail!("Tải gói cập nhật thất bại với mã HTTP {}", status.as_u16()),
        }
    }
    bail!("GitHub chuyển hướng tải quá nhiều lần")
}

fn download_redirect(location: &str) -> Result<Uri> {
    let uri: Uri = location
        .parse()
        .context("Đường dẫn chuyển hướng không hợp lệ")?;
    let allowed = uri.host().is_some_and(|host| {
        [
            "github.com",
            "release-assets.githubusercontent.com",
            "objects.githubusercontent.com",
        ]
        .iter()
        .any(|allowed| host.eq_ignore_ascii_case(allowed))
    });
    ensure!(
        uri.scheme_str() == Some("https")
            && allowed
            && uri.port_u16().is_none_or(|port| port == 443)
            && uri
                .authority()
                .is_some_and(|authority| !authority.as_str().contains('@')),
        "Đường dẫn tải chuyển ra ngoài máy chủ GitHub"
    );
    Ok(uri)
}

fn save_package(package: &Package, directory: &Path, reader: impl Read) -> Result<PathBuf> {
    let destination = directory.join(&package.filename);
    let check = Control::default();
    jobs::atomic(&destination, &check, Some(&package.sha256), |file| {
        let downloaded = io::copy(&mut reader.take(package.bytes + 1), file)?;
        ensure!(
            downloaded == package.bytes,
            "Dung lượng tệp tải không khớp bản phát hành"
        );
        Ok(())
    })?;
    Ok(destination)
}

#[cfg(any(windows, test))]
fn verify_installer(package: &Package, path: &Path) -> Result<()> {
    use std::{fs::File, io::Seek};
    ensure!(
        package.kind == PackageKind::Installer,
        "Hãy chọn gói cài đặt MSI"
    );
    ensure!(
        path.symlink_metadata()?.is_file(),
        "Tệp cài đặt phải là tệp thường"
    );
    let mut file = File::open(path)?;
    ensure!(
        file.metadata()?.len() == package.bytes,
        "Dung lượng gói cài đặt đã thay đổi"
    );
    let mut signature = [0; 8];
    file.read_exact(&mut signature)?;
    ensure!(
        signature == *b"\xd0\xcf\x11\xe0\xa1\xb1\x1a\xe1",
        "Gói cài đặt không phải MSI"
    );
    file.rewind()?;
    ensure!(
        jobs::digest(&mut file, &Control::default())? == package.sha256,
        "SHA-256 của gói cài đặt đã thay đổi"
    );
    Ok(())
}

#[cfg(any(windows, test))]
fn backup_before_install(package: &Package, path: &Path, library: &Path) -> Result<PathBuf> {
    verify_installer(package, path)?;
    let db =
        rusqlite::Connection::open_with_flags(library, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
            .context("Không mở được thư viện hiện tại")?;
    db.busy_timeout(Duration::from_secs(6))?;
    let destination = library
        .parent()
        .context("Không xác định được thư mục thư viện")?
        .join("sao-luu-cap-nhat");
    std::fs::create_dir_all(&destination).context("Không tạo được thư mục sao lưu")?;
    crate::catalog::backup(&db, &destination).context("Không sao lưu được thư viện trước cập nhật")
}

fn agent(timeout_seconds: u64, url: &Uri) -> Agent {
    let default_proxy = Proxy::try_from_env();
    let proxy = if default_proxy
        .as_ref()
        .is_some_and(|proxy| proxy.is_no_proxy(url))
    {
        None
    } else {
        ["https_proxy", "HTTPS_PROXY"]
            .iter()
            .filter_map(|key| std::env::var(key).ok())
            .find_map(|value| Proxy::new(value.trim()).ok())
            .or(default_proxy)
    };
    Agent::config_builder()
        .proxy(proxy)
        .https_only(true)
        .max_redirects(0)
        .http_status_as_error(false)
        .timeout_global(Some(Duration::from_secs(timeout_seconds)))
        .timeout_connect(Some(Duration::from_secs(12)))
        .tls_config(
            TlsConfig::builder()
                .provider(TlsProvider::NativeTls)
                .root_certs(RootCerts::PlatformVerifier)
                .build(),
        )
        .build()
        .into()
}
