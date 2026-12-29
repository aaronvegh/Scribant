//! A person's own devices, as the app's Settings, Devices shows them, and the code one offers for
//! the next (spec 5.3, 10.3, decision 0136): the link it stands for, drawn as a QR code's modules.
//!
//! The admin calls in [`crate::admin`] give plain data for `scribant admin`; these are views for
//! the app, built on them.

use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use ts_rs::TS;

use scribant_model::{EnrolmentCode, EnrolmentLink};

use crate::client::Account;
use crate::error::{ClientError, Result};

/// One of this person's devices that can sign in.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct DeviceView {
    /// Its id.
    pub id: String,
    /// Its name, as it enrolled.
    pub name: String,
    /// Its platform, such as `macos` or `ios`.
    pub platform: String,
    /// Whether it is this device.
    pub current: bool,
    /// When it last signed in, as RFC 3339, if ever.
    pub last_seen_at: Option<String>,
}

/// A code this device offers for its person's next, with what the new device needs with it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct DeviceOfferView {
    /// The QR code of the link, row by row, `true` dark, without its quiet zone.
    pub modules: Vec<Vec<bool>>,
    /// The org's address, for entering by hand.
    pub address: String,
    /// The code, for entering by hand.
    pub code: String,
    /// The org key's fingerprint, in lower-case hex, for comparing by hand.
    pub fingerprint: String,
    /// When the code lapses, as RFC 3339.
    pub expires_at: String,
}

/// What a link gives a new device: read from a scanned code, or a link opened from outside.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct EnrolmentLinkView {
    /// The org's address, with `:port` if not 443.
    pub address: String,
    /// The org key's fingerprint, in lower-case hex.
    pub fingerprint: String,
    /// The enrolment code.
    pub code: String,
}

impl From<&EnrolmentLink> for EnrolmentLinkView {
    fn from(link: &EnrolmentLink) -> Self {
        Self {
            address: link.address().to_owned(),
            fingerprint: link.fingerprint_hex(),
            code: link.code().to_string(),
        }
    }
}

/// Reads a link, strictly (decision 0136): anything else is refused.
///
/// # Errors
/// [`ClientError::NotAllowed`] if `text` is not an enrolment link.
pub fn read_link(text: &str) -> Result<EnrolmentLinkView> {
    EnrolmentLink::parse(text)
        .map(|link| EnrolmentLinkView::from(&link))
        .map_err(|_| ClientError::NotAllowed("not an enrolment link".into()))
}

/// The QR code of `text`, row by row, `true` dark, at medium error correction, which a phone's
/// camera reads from a screen across a room's light.
///
/// # Errors
/// [`ClientError::NotAllowed`] if `text` is too long for a QR code.
pub fn qr_modules(text: &str) -> Result<Vec<Vec<bool>>> {
    let code = qrcodegen::QrCode::encode_text(text, qrcodegen::QrCodeEcc::Medium)
        .map_err(|_| ClientError::NotAllowed("too long for a QR code".into()))?;
    let size = code.size();
    Ok((0..size)
        .map(|y| (0..size).map(|x| code.get_module(x, y)).collect())
        .collect())
}

fn rfc3339(at: OffsetDateTime) -> Result<String> {
    at.format(&time::format_description::well_known::Rfc3339)
        .map_err(|e| ClientError::Protocol(format!("a time out of range: {e}")))
}

impl Account {
    /// This person's devices that can sign in, this one first, then the rest as the server
    /// lists them, oldest first.
    ///
    /// # Errors
    /// [`ClientError::Network`] when offline; [`ClientError::Refused`] as the server refuses.
    pub async fn own_devices(&self) -> Result<Vec<DeviceView>> {
        let this = self
            .handle
            .call(|shared| Ok(shared.record()?.device.to_string()))
            .await?;
        let mut out = Vec::new();
        for device in self.devices(None).await? {
            if device.state != "active" {
                continue;
            }
            out.push(DeviceView {
                current: device.id == this,
                last_seen_at: device.last_seen_at.map(rfc3339).transpose()?,
                id: device.id,
                name: device.name,
                platform: device.platform,
            });
        }
        out.sort_by_key(|d| !d.current);
        Ok(out)
    }

    /// Offers a code for this person's next device, and the link it stands for as a QR code
    /// (decision 0136).
    ///
    /// # Errors
    /// As [`Account::offer_device`] and [`Account::enrolment_link`].
    pub async fn offer_a_device(&self) -> Result<DeviceOfferView> {
        let offered = self.offer_device().await?;
        let link = self.enrolment_link(&offered.code).await?;
        let code = EnrolmentCode::parse(&offered.code)
            .map_err(|_| ClientError::Protocol("the server's code is not a code".into()))?;
        Ok(DeviceOfferView {
            modules: qr_modules(&link.to_string())?,
            address: link.address().to_owned(),
            code: code.to_string(),
            fingerprint: link.fingerprint_hex(),
            expires_at: rfc3339(offered.expires_at)?,
        })
    }
}

/// An invitation, or a code to recover an account, as an Owner or Admin gives it to its
/// person outside the app (spec 10.3, decision 0136): the link to send, and what a device
/// needs to scan it or type it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InvitationView {
    /// The link, which opens the app with the org and the code filled in.
    pub link: String,
    /// The QR code of the link, row by row, `true` dark, without its quiet zone.
    pub modules: Vec<Vec<bool>>,
    /// The org's address, for entering by hand.
    pub address: String,
    /// The code, for entering by hand.
    pub code: String,
    /// The org key's fingerprint, in lower-case hex, for comparing by hand.
    pub fingerprint: String,
    /// When the code lapses, as RFC 3339.
    pub expires_at: String,
}

impl Account {
    /// What to give someone with the `code` an Owner or Admin issued for them, which lapses
    /// at `expires_at`: [`Account::invite`]'s, or [`Account::issue_code`]'s.
    ///
    /// # Errors
    /// As [`Account::enrolment_link`].
    pub async fn invitation(
        &self,
        code: &str,
        expires_at: time::OffsetDateTime,
    ) -> Result<InvitationView> {
        let link = self.enrolment_link(code).await?;
        let shown = EnrolmentCode::parse(code)
            .map_err(|_| ClientError::Protocol("the server's code is not a code".into()))?;
        let text = link.to_string();
        Ok(InvitationView {
            modules: qr_modules(&text)?,
            link: text,
            address: link.address().to_owned(),
            code: shown.to_string(),
            fingerprint: link.fingerprint_hex(),
            expires_at: rfc3339(expires_at)?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_link_makes_a_square_with_three_corner_marks() {
        let link = format!(
            "scribant://enrol?address=scribant.example.org&fingerprint={}&code=7K3QD-M0XWE-4RT9B-HZ2NV",
            "ab".repeat(32)
        );
        let modules = qr_modules(&link).expect("a link fits");
        let size = modules.len();
        assert!(modules.iter().all(|row| row.len() == size));
        // Each finder pattern's outer ring is dark, and the ring inside it light.
        for (x, y) in [(0, 0), (size - 7, 0), (0, size - 7)] {
            assert!(modules[y][x] && modules[y + 6][x + 6]);
            assert!(!modules[y + 1][x + 1]);
            assert!(modules[y + 3][x + 3]);
        }
    }

    #[test]
    fn too_much_is_refused() {
        assert!(matches!(
            qr_modules(&"x".repeat(4000)),
            Err(ClientError::NotAllowed(_))
        ));
    }

    #[test]
    fn a_link_is_read_and_anything_else_refused() {
        let link = format!(
            "scribant://enrol?address=scribant.example.org:8443&fingerprint={}&code=7K3QD-M0XWE-4RT9B-HZ2NV",
            "0f".repeat(32)
        );
        let read = read_link(&link).expect("a link");
        assert_eq!(read.address, "scribant.example.org:8443");
        assert_eq!(read.fingerprint, "0f".repeat(32));
        assert!(matches!(
            read_link("https://example.org"),
            Err(ClientError::NotAllowed(_))
        ));
    }
}
