use std::fmt::Write as _;

use base64::{Engine as _, engine::general_purpose::STANDARD};
use rustls::{
    RootCertStore,
    pki_types::{CertificateDer, pem::PemObject as _},
};

use crate::ClientError;

/// Public certificates supplied by a deployment as trust anchors.
pub struct CaCertificates {
    certs: Vec<CertificateDer<'static>>,
    pub(crate) roots: RootCertStore,
}

impl CaCertificates {
    /// Decode and validate the certificates in a provisioned PEM file.
    pub fn from_pem(pem: &[u8]) -> Result<Self, ClientError> {
        let mut roots = RootCertStore::empty();
        let mut certs = Vec::new();
        for cert in CertificateDer::pem_slice_iter(pem) {
            let cert = cert.map_err(|_| ClientError::TlsFailed)?;
            roots
                .add(cert.clone())
                .map_err(|_| ClientError::TlsFailed)?;
            certs.push(cert);
        }
        if roots.is_empty() {
            return Err(ClientError::TlsFailed);
        }
        Ok(Self { certs, roots })
    }

    /// Encode only the decoded public certificates, discarding other PEM sections.
    #[must_use]
    pub fn to_pem(&self) -> String {
        let mut pem = String::new();
        for cert in &self.certs {
            pem.push_str("-----BEGIN CERTIFICATE-----\n");
            let base64 = STANDARD.encode(cert);
            for offset in (0..base64.len()).step_by(64) {
                let end = (offset + 64).min(base64.len());
                writeln!(pem, "{}", &base64[offset..end]).expect("write to String");
            }
            pem.push_str("-----END CERTIFICATE-----\n");
        }
        pem
    }
}
