use std::{
    collections::{HashMap, hash_map::Entry},
    time::Instant,
};

use secrecy::{ExposeSecret, SecretString};
use sha2::{Digest, Sha256};

use super::{MemberBinding, MemberCredentialAuthorization};
use crate::{config::TokenHash, observations::ObservationProjection};

/// Server-local authorizations indexed by a digest of each opaque bearer.
#[derive(Default)]
pub struct MemberCredentials {
    issued: HashMap<TokenHash, MemberCredentialAuthorization>,
}

impl MemberCredentials {
    /// Locate the Run and Member to load before checking a bearer.
    pub(crate) fn binding(&self, token: &SecretString, now: Instant) -> Option<MemberBinding> {
        let digest: TokenHash = Sha256::digest(token.expose_secret().as_bytes()).into();
        let authorization = self.issued.get(&digest)?;
        (now < authorization.expires_at).then(|| authorization.binding.clone())
    }

    /// Issue a credential while the verified binding is still current.
    ///
    /// The returned bearer belongs to the authenticated Worker.
    ///
    /// # Errors
    ///
    /// Returns an error if the operating system cannot provide randomness.
    pub fn issue(
        &mut self,
        authorization: MemberCredentialAuthorization,
        current_seat: &MemberBinding,
        observations: &ObservationProjection,
        now: Instant,
    ) -> Result<Option<SecretString>, getrandom::Error> {
        if !authorization.authenticate(current_seat, observations, now) {
            return Ok(None);
        }
        let mut server_randomness = [0; 32];
        getrandom::fill(&mut server_randomness)?;
        self.issued.retain(|_, member| member.expires_at > now);
        let token = SecretString::from(hex::encode(server_randomness));
        let digest = Sha256::digest(token.expose_secret().as_bytes()).into();
        match self.issued.entry(digest) {
            Entry::Vacant(entry) => {
                entry.insert(authorization);
                Ok(Some(token))
            }
            Entry::Occupied(_) => Ok(None),
        }
    }

    /// Verify a credential against the server's current seat and observation.
    pub fn authenticate(
        &self,
        token: &SecretString,
        current_seat: &MemberBinding,
        observations: &ObservationProjection,
        now: Instant,
    ) -> bool {
        let digest: TokenHash = Sha256::digest(token.expose_secret().as_bytes()).into();
        self.issued
            .get(&digest)
            .is_some_and(|member| member.authenticate(current_seat, observations, now))
    }
}
