use std::{
    fmt::Write as _,
    sync::{Arc, OnceLock},
};

use base64::{Engine as _, engine::general_purpose::STANDARD};
use rustls::{
    RootCertStore,
    pki_types::{CertificateDer, pem::PemObject as _},
};

use crate::ClientError;

#[cfg(all(test, target_os = "macos"))]
mod tests;
#[cfg(all(test, target_os = "macos"))]
pub(super) use tests::http2_unary_response_reset;

#[allow(
    deprecated,
    reason = "Use the workspace's Rustls crypto provider explicitly"
)]
pub(crate) fn client_config(
    private_roots: Option<&RootCertStore>,
) -> Result<rustls::ClientConfig, ClientError> {
    let builder = rustls::ClientConfig::builder_with_provider(Arc::new(
        rustls::crypto::ring::default_provider(),
    ))
    .with_safe_default_protocol_versions()
    .map_err(|_| ClientError::TlsFailed)?;

    #[cfg(target_os = "macos")]
    if private_roots.is_none()
        && std::env::var_os("SSL_CERT_FILE").is_none()
        && std::env::var_os("SSL_CERT_DIR")
            .is_none_or(|dirs| std::env::split_paths(&dirs).all(|path| path.as_os_str().is_empty()))
    {
        use rustls_platform_verifier::BuilderVerifierExt as _;

        let verifier = builder
            .with_platform_verifier()
            .map_err(|_| ClientError::TlsFailed)?;
        return Ok(verifier.with_no_client_auth());
    }

    static NATIVE_ROOTS: OnceLock<RootCertStore> = OnceLock::new();
    let roots = private_roots.unwrap_or_else(|| {
        NATIVE_ROOTS.get_or_init(|| {
            let mut roots = rustls::RootCertStore::empty();
            roots.add_parsable_certificates(rustls_native_certs::load_native_certs().certs);
            roots
        })
    });
    Ok(builder
        .with_root_certificates(roots.clone())
        .with_no_client_auth())
}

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
