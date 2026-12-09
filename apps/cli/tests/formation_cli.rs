use std::{cell::Cell, ffi::OsString};

use azami_cli::operator_client;
use azami_config::{
    CredentialKeyring, CredentialScope, CredentialStore, CredentialTarget, Environment, Invocation,
    KeyringError, ResolveInputs, SecretString, resolve,
};

struct NoKeyring;

impl CredentialKeyring for NoKeyring {
    fn read(&self, _: &CredentialTarget) -> Result<Option<SecretString>, KeyringError> {
        Err(KeyringError::Unavailable)
    }

    fn write(&self, _: &CredentialTarget, _: &SecretString) -> Result<(), KeyringError> {
        Err(KeyringError::Unavailable)
    }
}

#[test]
fn uses_the_enrolled_client_for_the_resolved_origin_only() {
    let directory = tempfile::tempdir().unwrap();
    let store = CredentialStore::new(Some(directory.path().join("credentials")), NoKeyring);
    let environment = Environment::default();
    let invocation = Invocation {
        server_url: Some("https://operator.example.test".into()),
        ..Invocation::default()
    };
    let settings = resolve(ResolveInputs::default(), &environment, &invocation).unwrap();

    let other =
        CredentialTarget::new("https://other.example.test", CredentialScope::Client).unwrap();
    let worker =
        CredentialTarget::new("https://operator.example.test", CredentialScope::Worker).unwrap();
    for target in [&other, &worker] {
        store
            .save_enrollment(target, Ok(SecretString::from("fixture-other")))
            .unwrap();
    }

    let failure = operator_client(&settings, &store, None, None, true)
        .err()
        .unwrap();
    let failure = failure.report();
    assert_eq!(failure.code, "client_authentication_failed");
    assert!(!failure.retry_safe);

    let target =
        CredentialTarget::new("https://operator.example.test", CredentialScope::Client).unwrap();
    store
        .save_enrollment(&target, Ok(SecretString::from("fixture-operator")))
        .unwrap();
    assert!(operator_client(&settings, &store, None, None, true).is_ok());
}

#[test]
fn reads_explicit_input_before_the_environment_and_never_falls_back_after_rejection() {
    let environment = Environment::default();
    let invocation = Invocation {
        server_url: Some("https://operator.example.test".into()),
        ..Invocation::default()
    };
    let settings = resolve(ResolveInputs::default(), &environment, &invocation).unwrap();
    let store = CredentialStore::new(None, NoKeyring);
    let mut valid = b"fixture-stdin\n".as_slice();
    assert!(
        operator_client(
            &settings,
            &store,
            Some(&mut valid),
            Some(OsString::new()),
            false
        )
        .is_ok()
    );

    let mut invalid = b"private fixture value\n".as_slice();
    let failure = operator_client(
        &settings,
        &store,
        Some(&mut invalid),
        Some("fixture-environment".into()),
        true,
    )
    .err()
    .unwrap();
    let failure = failure.report();
    assert_eq!(failure.code, "invalid_configuration");
    assert!(!failure.message.contains("private fixture value"));
}

#[test]
fn missing_endpoint_rejects_before_looking_up_credentials() {
    struct ReadCounter<'a>(&'a Cell<u32>);
    impl CredentialKeyring for ReadCounter<'_> {
        fn read(&self, _: &CredentialTarget) -> Result<Option<SecretString>, KeyringError> {
            self.0.set(self.0.get() + 1);
            Ok(None)
        }

        fn write(&self, _: &CredentialTarget, _: &SecretString) -> Result<(), KeyringError> {
            unreachable!()
        }
    }

    let environment = Environment::default();
    let invocation = Invocation::default();
    let settings = resolve(ResolveInputs::default(), &environment, &invocation).unwrap();
    let reads = Cell::new(0);
    let store = CredentialStore::new(None, ReadCounter(&reads));
    let failure = operator_client(&settings, &store, None, None, true)
        .err()
        .unwrap();
    let failure = failure.report();
    assert_eq!(failure.code, "invalid_configuration");
    assert_eq!(reads.get(), 0);
}
