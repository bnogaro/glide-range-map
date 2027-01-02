//! Reads files from the sites that publish them.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::time::Duration;

use crate::library::write_whole;
use crate::messages::{DETAIL, Error, Message};

/// Far above the largest map there is, and only there to stop.
const LARGEST_BYTES: u64 = 1_000_000_000;
/// Without an answer for this long, the site is given up.
const PATIENCE: Duration = Duration::from_secs(30);

/// Why nothing could be read at an address.
#[derive(Debug)]
pub enum Failure {
    /// The site answers that it has nothing there.
    NotFound,
    /// The site cannot be reached, mostly because this computer has no internet.
    Unreachable(String),
    Other(String),
}

/// Reads what is at an address. The tests answer in the place of the sites.
pub trait Internet: Send + Sync {
    /// What is there, and how many bytes when the site says so. Otherwise, the reason.
    fn open(&self, address: &str) -> Result<(Box<dyn Read>, Option<u64>), Failure>;
}

/// The real one.
pub struct Web;

impl Internet for Web {
    fn open(&self, address: &str) -> Result<(Box<dyn Read>, Option<u64>), Failure> {
        // The certificates of the system, for networks that have their own.
        let tls = ureq::tls::TlsConfig::builder()
            .root_certs(ureq::tls::RootCerts::PlatformVerifier)
            .unversioned_rustls_crypto_provider(rustls::crypto::aws_lc_rs::default_provider().into())
            .build();
        let agent = ureq::Agent::config_builder()
            .https_only(true)
            .tls_config(tls)
            .timeout_connect(Some(PATIENCE))
            .timeout_recv_response(Some(PATIENCE))
            .timeout_per_read(Some(PATIENCE))
            .build()
            .new_agent();
        let body = agent.get(address).call().map_err(|error| match error {
            ureq::Error::StatusCode(404 | 410) => Failure::NotFound,
            error @ (ureq::Error::Io(_)
            | ureq::Error::Timeout(_)
            | ureq::Error::HostNotFound
            | ureq::Error::ConnectionFailed) => Failure::Unreachable(error.to_string()),
            other => Failure::Other(other.to_string()),
        })?;
        let body = body.into_body();
        let length = body.content_length();
        Ok((Box::new(body.into_reader()), length))
    }
}

/// How far a download is, for the window, which can also stop it.
#[derive(Default)]
pub struct Progress {
    /// From 1.
    pub file: AtomicUsize,
    pub files: AtomicUsize,
    pub bytes: AtomicU64,
    pub is_cancelled: AtomicBool,
}

/// Copy what is at an address: all of it, or an error.
pub fn copy(internet: &dyn Internet, address: &str, to: &mut dyn Write, progress: &Progress) -> Result<(), Error> {
    let site = address.split('/').nth(2).unwrap_or(address);
    let file = address.rsplit('/').next().unwrap_or(address);
    let message = |template, reason: &str| {
        let detail = format!("{address}: {reason}");
        Message::new(template, vec![("site", site.into()), ("file", file.into()), (DETAIL, detail.into())])
    };
    let stopped = |reason: &str| {
        Error::Refused(message("the download of {file} from {site} stopped before its end: try again", reason))
    };
    let (mut from, length) = internet.open(address).map_err(|failure| match failure {
        Failure::NotFound => Error::NotPublished(message("{site} does not have the file {file}", "not found")),
        Failure::Unreachable(reason) => {
            Error::Refused(message("{site} does not answer: check your internet connection, then try again", &reason))
        }
        Failure::Other(reason) => {
            Error::Refused(message("{site} could not send the file {file}: try again later", &reason))
        }
    })?;
    let mut part = vec![0; 1 << 16];
    let mut bytes = 0;
    loop {
        if progress.is_cancelled.load(Ordering::Relaxed) {
            return Err(stopped("cancelled"));
        }
        let count = from.read(&mut part).map_err(|error| stopped(&error.to_string()))?;
        if count == 0 {
            break;
        }
        bytes += count as u64;
        if bytes > LARGEST_BYTES {
            return Err(stopped("too large"));
        }
        to.write_all(&part[..count]).map_err(|error| Error::File { path: file.to_owned(), source: error })?;
        progress.bytes.store(bytes, Ordering::Relaxed);
    }
    // Half a file of airspace could look whole.
    if length.is_some_and(|length| length != bytes) {
        return Err(stopped("incomplete"));
    }
    Ok(())
}

/// A folder of downloaded files that are replaced together.
pub struct Shelf<'a> {
    pub internet: &'a dyn Internet,
    /// Where the files are kept, so that each one is downloaded once.
    pub folder: Option<PathBuf>,
}

impl<'a> Shelf<'a> {
    /// The folder of this name, in the one where all of them are kept.
    pub fn new(internet: &'a dyn Internet, kept: Option<&Path>, name: &str) -> Self {
        Self { internet, folder: kept.map(|kept| kept.join(name)) }
    }

    /// Read a kept file, or else download it, and keep it only when it can be read.
    pub fn read<T>(&self, address: &str, parse: impl Fn(&[u8]) -> Result<T, Error>) -> Result<T, Error> {
        let kept = self.folder.as_ref().map(|folder| folder.join(address.rsplit('/').next().unwrap_or(address)));
        let known = kept.as_ref().and_then(|kept| std::fs::read(kept).ok());
        if let Some(found) = known.and_then(|data| parse(&data).ok()) {
            return Ok(found);
        }
        let mut data = Vec::new();
        copy(self.internet, address, &mut data, &Progress::default())?;
        let found = parse(&data)?;
        if let Some(kept) = kept {
            // Without it, the next booklet only takes longer.
            let _ = write_whole(&kept, &data);
        }
        Ok(found)
    }

    /// Remove the other folders whose name starts like this one's: what they have is out of date, or not in force yet.
    pub fn forget_others(&self, start: &str) {
        let Some(folder) = &self.folder else { return };
        let others = folder.parent().and_then(|kept| std::fs::read_dir(kept).ok()).into_iter().flatten().flatten();
        for other in others.filter(|other| Some(other.file_name().as_os_str()) != folder.file_name()) {
            if other.file_name().to_string_lossy().starts_with(start) {
                let _ = std::fs::remove_dir_all(other.path());
            }
        }
    }
}
