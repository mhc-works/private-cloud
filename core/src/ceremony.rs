//! Begun passkey ceremonies. They live only in memory: a restart discards them, and the client begins again.

use std::collections::VecDeque;
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use tokio::time::Instant;

use crate::secret;

pub const VALIDITY: Duration = Duration::from_secs(5 * 60);
const MAXIMUM_CEREMONIES: usize = 1024;

struct Ceremony<T> {
    id: String,
    expires_at: Instant,
    state: T,
}

/// Oldest first; all have the same validity, so the oldest also expires first.
pub struct CeremonyStore<T>(Mutex<VecDeque<Ceremony<T>>>);

impl<T> CeremonyStore<T> {
    pub fn new() -> Self {
        Self(Mutex::new(VecDeque::new()))
    }

    /// Keeps the state and returns the ID under which `take` finds it. When the store is full, the oldest one gives
    /// way: refusing new ones would let a flood of requests lock everybody out.
    pub fn insert(&self, state: T) -> String {
        let id = secret::random_token();
        let now = Instant::now();
        let mut ceremonies = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        while ceremonies.len() >= MAXIMUM_CEREMONIES
            || ceremonies
                .front()
                .is_some_and(|oldest| oldest.expires_at <= now)
        {
            ceremonies.pop_front();
        }
        ceremonies.push_back(Ceremony {
            id: id.clone(),
            expires_at: now + VALIDITY,
            state,
        });
        id
    }

    /// Removes the ceremony, so it works only once, also if its completion fails.
    pub fn take(&self, id: &str) -> Option<T> {
        let mut ceremonies = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let position = ceremonies.iter().position(|ceremony| ceremony.id == id)?;
        ceremonies
            .remove(position)
            .filter(|ceremony| ceremony.expires_at > Instant::now())
            .map(|ceremony| ceremony.state)
    }
}
