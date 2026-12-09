use std::{
    collections::{HashMap, hash_map::Entry},
    time::Instant,
};

use secrecy::{ExposeSecret, SecretString};
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq as _;

use super::{MemberBinding, MemberCredentialAuthorization, PendingMemberCredential};
use crate::{config::TokenHash, observations::ObservationProjection};

/// Server-local authorizations indexed by a digest of each opaque bearer.
#[derive(Default)]
pub struct MemberCredentials {
    issued: HashMap<TokenHash, MemberCredentialAuthorization>,
    prepared: HashMap<(String, String), PreparedExchange>,
}

struct PreparedExchange {
    digest: TokenHash,
    pending: PendingMemberCredential,
    expires_at: Instant,
}

impl MemberCredentials {
    /// Keep the newest preparation for each live Run and Member pair.
    pub(crate) fn prepare_exchange(
        &mut self,
        seat: &MemberBinding,
        pending: PendingMemberCredential,
        now: Instant,
        lifetime: std::time::Duration,
    ) -> Result<Option<SecretString>, getrandom::Error> {
        let Some(expires_at) = now.checked_add(lifetime) else {
            return Ok(None);
        };
        let token = random_token()?;
        self.prepared
            .retain(|_, preparation| now < preparation.expires_at);
        self.prepared.insert(
            (seat.run_id.clone(), seat.member_id.clone()),
            PreparedExchange {
                digest: token_digest(token.expose_secret()),
                pending,
                expires_at,
            },
        );
        Ok(Some(token))
    }

    /// Consume only the latest proof issued for this exact Member.
    pub(crate) fn take_preparation(
        &mut self,
        seat: &MemberBinding,
        token: &str,
        now: Instant,
    ) -> Option<PendingMemberCredential> {
        let key = (seat.run_id.clone(), seat.member_id.clone());
        let Entry::Occupied(entry) = self.prepared.entry(key) else {
            return None;
        };
        let prepared = entry.get();
        (now < prepared.expires_at && bool::from(prepared.digest.ct_eq(&token_digest(token))))
            .then(|| entry.remove().pending)
    }

    /// Locate the Run and Member to load before checking a bearer.
    pub(crate) fn binding(&self, token: &SecretString, now: Instant) -> Option<MemberBinding> {
        let digest = token_digest(token.expose_secret());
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
        self.issued.retain(|_, member| member.expires_at > now);
        let token = random_token()?;
        let digest = token_digest(token.expose_secret());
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
        let digest = token_digest(token.expose_secret());
        self.issued
            .get(&digest)
            .is_some_and(|member| member.authenticate(current_seat, observations, now))
    }
}

fn token_digest(token: &str) -> TokenHash {
    Sha256::digest(token.as_bytes()).into()
}

fn random_token() -> Result<SecretString, getrandom::Error> {
    let mut bytes = [0; 32];
    getrandom::fill(&mut bytes)?;
    Ok(SecretString::from(hex::encode(bytes)))
}
