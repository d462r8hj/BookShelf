//! KOReader sync protocol (koreader-sync-server, Calibre-Web-Automated, Komga's /koreader).

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::error::Result;
use crate::http::{HttpRequest, HttpTransport, api_url, send};
use crate::md5::{md5, md5_hex};
use crate::model::{DeviceInfo, ReadingPosition, RemoteProgress};

/// KOReader's "partial MD5" fingerprint: 1 KiB samples at 0, 1 KiB, 4 KiB, 16 KiB … 1 GiB.
#[uniffi::export]
pub fn koreader_digest(path: &str) -> Option<String> {
    let mut file = File::open(path).ok()?;
    let mut sampled = Vec::new();
    for i in -1i32..=10 {
        let offset: u64 = if i < 0 { 0 } else { 1024u64 << (2 * i) };
        file.seek(SeekFrom::Start(offset)).ok()?;
        let mut chunk = vec![0u8; 1024];
        let mut filled = 0;
        while filled < chunk.len() {
            match file.read(&mut chunk[filled..]) {
                Ok(0) => break,
                Ok(n) => filled += n,
                Err(_) => return None,
            }
        }
        if filled == 0 {
            break;
        }
        sampled.extend_from_slice(&chunk[..filled]);
    }
    Some(md5(&sampled).iter().map(|b| format!("{b:02x}")).collect())
}

pub struct KoSync {
    pub base_url: String,
    pub user: String,
    pub password: String,
}

#[derive(Debug, Serialize, Deserialize)]
struct Progress {
    document: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    progress: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    percentage: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    device: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    device_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    timestamp: Option<f64>,
}

impl KoSync {
    fn request(&self, method: &str, path: &str) -> Result<HttpRequest> {
        Ok(
            HttpRequest::new(method, api_url(&self.base_url, path, &[])?)
                .header("x-auth-user", self.user.clone())
                .header("x-auth-key", md5_hex(self.password.as_bytes()))
                .header("Accept", "application/vnd.koreader.v1+json"),
        )
    }

    pub fn validate(&self, transport: &Arc<dyn HttpTransport>) -> Result<()> {
        send(transport, self.request("GET", "/users/auth")?)?;
        Ok(())
    }

    /// The stored position, unless this device wrote it.
    pub fn progress(
        &self,
        transport: &Arc<dyn HttpTransport>,
        document: &str,
        is_paged: bool,
        device: &DeviceInfo,
    ) -> Result<Option<RemoteProgress>> {
        let response = send(
            transport,
            self.request("GET", &format!("/syncs/progress/{document}"))?,
        )?;
        let Ok(progress) = serde_json::from_slice::<Progress>(&response.body) else {
            return Ok(None);
        };
        let Some(percentage) = progress.percentage else {
            return Ok(None);
        };
        if progress.device_id.as_deref() == Some(device.id.as_str()) {
            return Ok(None);
        }
        Ok(Some(RemoteProgress {
            position: position_from(progress.progress.as_deref(), percentage, is_paged),
            modified: progress.timestamp.map(|t| (t * 1000.0) as i64).unwrap_or(0),
        }))
    }

    pub fn push(
        &self,
        transport: &Arc<dyn HttpTransport>,
        document: &str,
        position: &ReadingPosition,
        device: &DeviceInfo,
    ) -> Result<()> {
        let Some(progress) = progress_string(position) else {
            return Ok(());
        };
        let body = Progress {
            document: document.into(),
            progress: Some(progress),
            percentage: Some((position.progress * 10000.0).round() / 10000.0),
            device: Some(device.name.clone()),
            device_id: Some(device.id.clone()),
            timestamp: None,
        };
        send(
            transport,
            self.request("PUT", "/syncs/progress")?
                .json(&serde_json::to_value(body)?),
        )?;
        Ok(())
    }
}

/// KOReader's progress string: a page number, or an XPointer into the n-th spine item.
pub fn progress_string(position: &ReadingPosition) -> Option<String> {
    if let Some(page) = position.page {
        Some(page.to_string())
    } else {
        position
            .resource_index
            .map(|index| format!("/body/DocFragment[{}].0", index + 1))
    }
}

pub fn position_from(progress: Option<&str>, percentage: f64, is_paged: bool) -> ReadingPosition {
    let mut position = ReadingPosition::at(percentage);
    if let Some(value) = progress {
        if is_paged {
            position.page = value.trim().parse().ok();
        } else if let Some(start) = value.find("DocFragment[") {
            let digits: String = value[start + 12..]
                .chars()
                .take_while(|c| c.is_ascii_digit())
                .collect();
            position.resource_index = digits.parse::<u32>().ok().and_then(|n| n.checked_sub(1));
        }
    }
    position.finished = percentage >= 0.999;
    position
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn partial_md5_matches_koreader() {
        // Same samples KOReader reads: offsets 0, 1K, 4K, 16K … within a 20 000 byte file.
        let mut file = tempfile::NamedTempFile::new().unwrap();
        let data: Vec<u8> = (0..20_000u32).map(|i| (i * 7 % 251) as u8).collect();
        file.write_all(&data).unwrap();
        let mut expected = Vec::new();
        for offset in [0usize, 1024, 4096, 16384] {
            expected.extend_from_slice(&data[offset..(offset + 1024).min(data.len())]);
        }
        assert_eq!(
            koreader_digest(file.path().to_str().unwrap()).unwrap(),
            md5_hex(&expected)
        );
    }

    #[test]
    fn progress_strings() {
        let mut position = ReadingPosition::at(0.5);
        position.resource_index = Some(2);
        assert_eq!(
            progress_string(&position).as_deref(),
            Some("/body/DocFragment[3].0")
        );
        let parsed = position_from(Some("/body/DocFragment[3]/body/p[4]/text().17"), 0.5, false);
        assert_eq!(parsed.resource_index, Some(2));
        assert_eq!(position_from(Some("12"), 1.0, true).page, Some(12));
        assert!(position_from(None, 1.0, true).finished);
    }
}
