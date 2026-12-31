//! Reads files from the sites that publish them.

use std::io::{Read, Write};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::time::Duration;

use crate::messages::Error;

/// Far above the largest map there is, and only there to stop.
const LARGEST_BYTES: u64 = 1_000_000_000;
/// Without an answer for this long, the site is given up.
const PATIENCE: Duration = Duration::from_secs(30);

/// Reads what is at an address. The tests answer in the place of the sites.
pub trait Internet: Send + Sync {
    /// What is there, and how many bytes when the site says so. Otherwise, the reason.
    fn open(&self, address: &str) -> Result<(Box<dyn Read>, Option<u64>), String>;
}

/// The real one.
pub struct Web;

impl Internet for Web {
    fn open(&self, address: &str) -> Result<(Box<dyn Read>, Option<u64>), String> {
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
        let body = agent.get(address).call().map_err(|error| error.to_string())?.into_body();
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
    let failed = |reason: String| {
        let values = vec![("address", address.into()), ("reason", reason.into())];
        Error::new("{address} could not be downloaded: {reason}", values)
    };
    let (mut from, length) = internet.open(address).map_err(failed)?;
    let mut part = vec![0; 1 << 16];
    let mut bytes = 0;
    loop {
        if progress.is_cancelled.load(Ordering::Relaxed) {
            return Err(failed("cancelled".to_owned()));
        }
        let count = from.read(&mut part).map_err(|error| failed(error.to_string()))?;
        if count == 0 {
            break;
        }
        bytes += count as u64;
        if bytes > LARGEST_BYTES {
            return Err(failed("too large".to_owned()));
        }
        to.write_all(&part[..count]).map_err(|error| failed(error.to_string()))?;
        progress.bytes.store(bytes, Ordering::Relaxed);
    }
    // Half a file of airspace could look whole.
    if length.is_some_and(|length| length != bytes) {
        return Err(failed("incomplete".to_owned()));
    }
    Ok(())
}
