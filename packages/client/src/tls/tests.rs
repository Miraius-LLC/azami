use std::{sync::Arc, time::Duration};

use rcgen::{
    BasicConstraints, Certificate, CertificateParams, ExtendedKeyUsagePurpose, IsCa, Issuer,
    KeyPair, KeyUsagePurpose, date_time_ymd,
};
use rustls::{
    CertificateError, Error,
    client::danger::ServerCertVerifier as _,
    pki_types::{ServerName, UnixTime},
};
use rustls_platform_verifier::Verifier;

fn fixture_ca() -> (Certificate, Issuer<'static, KeyPair>) {
    let mut params = CertificateParams::default();
    params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
    params.key_usages = vec![KeyUsagePurpose::KeyCertSign];
    let key = KeyPair::generate().unwrap();
    let cert = params.self_signed(&key).unwrap();
    (cert, Issuer::new(params, key))
}

fn january_first(year: i32) -> UnixTime {
    let timestamp = date_time_ymd(year, 1, 1)
        .unix_timestamp()
        .try_into()
        .unwrap();
    UnixTime::since_unix_epoch(Duration::from_secs(timestamp))
}

#[test]
#[allow(
    deprecated,
    reason = "Use the same explicit provider as the production TLS configuration"
)]
fn platform_verification_checks_trust_hostname_and_expiration() {
    let (root, issuer) = fixture_ca();
    let (_, unrelated_issuer) = fixture_ca();
    let verifier = Verifier::new_with_extra_roots(
        [root.der().clone()],
        Arc::new(rustls::crypto::ring::default_provider()),
    )
    .unwrap();

    let mut params = CertificateParams::new(vec!["server.example.test".into()]).unwrap();
    params.not_before = date_time_ymd(2025, 1, 1);
    params.not_after = date_time_ymd(2027, 1, 1);
    params.extended_key_usages = vec![ExtendedKeyUsagePurpose::ServerAuth];
    let leaf_key = KeyPair::generate().unwrap();
    let leaf = params.signed_by(&leaf_key, &issuer).unwrap();
    let untrusted_leaf = params.signed_by(&leaf_key, &unrelated_issuer).unwrap();
    let name = ServerName::try_from("server.example.test").unwrap();
    let wrong_name = ServerName::try_from("different.example.test").unwrap();
    let valid_time = january_first(2026);

    verifier
        .verify_server_cert(leaf.der(), &[], &name, &[], valid_time)
        .unwrap();
    assert!(matches!(
        verifier.verify_server_cert(untrusted_leaf.der(), &[], &name, &[], valid_time),
        Err(Error::InvalidCertificate(_))
    ));
    assert!(matches!(
        verifier.verify_server_cert(leaf.der(), &[], &wrong_name, &[], valid_time),
        Err(Error::InvalidCertificate(CertificateError::NotValidForName))
    ));
    assert!(matches!(
        verifier.verify_server_cert(leaf.der(), &[], &name, &[], january_first(2028)),
        Err(Error::InvalidCertificate(_))
    ));
}
