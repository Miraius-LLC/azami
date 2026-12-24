use std::{
    collections::{HashMap, hash_map::Entry},
    time::Instant,
};

use secrecy::{ExposeSecret, SecretString};
use sha2::{Digest, Sha256};

use super::{MemberBinding, MemberCredentialAuthorization, PendingMemberCredential};
use crate::{config::TokenHash, observations::ObservationProjection};

/// Server-local authorizations indexed by a digest of each opaque bearer.
#[derive(Default)]
pub struct MemberCredentials {
    issued: HashMap<TokenHash, IssuedMember>,
    prepared: HashMap<TokenHash, PreparedExchange>,
}

struct IssuedMember {
    authorization: MemberCredentialAuthorization,
    origin: String,
    worker_digest: TokenHash,
}

struct PreparedExchange {
    pending: PendingMemberCredential,
    expires_at: Instant,
}

pub(crate) enum PreparationRejection {
    Unrecognized,
    Expired,
}

impl MemberCredentials {
    /// Reclaim expired entries before crossing the ledger's issuance boundary.
    pub(crate) fn prune_expired(&mut self, now: Instant) {
        self.prepared
            .retain(|_, preparation| now < preparation.expires_at);
        self.issued
            .retain(|_, member| now < member.authorization.expires_at);
    }

    /// Keep concurrent preparations independent until consumption or expiry.
    pub(crate) fn prepare_exchange(
        &mut self,
        pending: PendingMemberCredential,
        now: Instant,
        lifetime: std::time::Duration,
    ) -> Result<Option<SecretString>, getrandom::Error> {
        let Some(expires_at) = now.checked_add(lifetime) else {
            return Ok(None);
        };
        let token = random_token()?;
        match self.prepared.entry(token_digest(token.expose_secret())) {
            Entry::Vacant(entry) => {
                entry.insert(PreparedExchange {
                    pending,
                    expires_at,
                });
                Ok(Some(token))
            }
            Entry::Occupied(_) => Ok(None),
        }
    }

    /// Consume only the presented proof issued for this exact seat.
    pub(crate) fn take_preparation(
        &mut self,
        seat: &MemberBinding,
        token: &str,
        now: Instant,
    ) -> Result<PendingMemberCredential, PreparationRejection> {
        let Entry::Occupied(entry) = self.prepared.entry(token_digest(token)) else {
            return Err(PreparationRejection::Unrecognized);
        };
        let prepared = entry.get();
        if &prepared.pending.binding != seat {
            return Err(PreparationRejection::Unrecognized);
        }
        if now >= prepared.expires_at {
            return Err(PreparationRejection::Expired);
        }
        Ok(entry.remove().pending)
    }

    /// Locate the Run and Member to load before checking a bearer.
    pub(crate) fn binding(&self, token: &SecretString, now: Instant) -> Option<MemberBinding> {
        let digest = token_digest(token.expose_secret());
        let authorization = &self.issued.get(&digest)?.authorization;
        (now < authorization.expires_at).then(|| authorization.binding.clone())
    }

    pub(crate) fn worker_digest(
        &self,
        token: &str,
        origin: &str,
        now: Instant,
    ) -> Option<TokenHash> {
        let issued = self.issued.get(&token_digest(token))?;
        (origin == issued.origin && now < issued.authorization.expires_at)
            .then_some(issued.worker_digest)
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
        (origin, worker_digest): (&str, TokenHash),
        current_seat: &MemberBinding,
        observations: &ObservationProjection,
        now: Instant,
    ) -> Result<Option<SecretString>, getrandom::Error> {
        if !authorization.authenticate(current_seat, observations, now) {
            return Ok(None);
        }
        let token = random_token()?;
        let digest = token_digest(token.expose_secret());
        match self.issued.entry(digest) {
            Entry::Vacant(entry) => {
                entry.insert(IssuedMember {
                    authorization,
                    origin: origin.to_owned(),
                    worker_digest,
                });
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
        self.issued.get(&digest).is_some_and(|member| {
            member
                .authorization
                .authenticate(current_seat, observations, now)
        })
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
