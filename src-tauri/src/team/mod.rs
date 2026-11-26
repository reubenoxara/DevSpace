//! Team locks (ADR-0014): concurrency keys held in a bucket the team shares,
//! so teammates' DevSpaces don't run the same pipeline at once. Only
//! DevSpace's coordinator and app use the store, never an agent or a run.
//!
//! The rules it keeps:
//!
//! - **One object per key**, `<prefix><sha256 of the key>.json`, holding the
//!   holder, the pipeline's name, when it was taken and renewed, when it
//!   expires and the pipeline run's id. Never the key: it names a client repo,
//!   so it's client data and stays on this Mac.
//! - **Only one writer wins.** Every write is conditional: a free key is
//!   taken with "only if absent", anything else with "only if unchanged since
//!   I read it" (the object's ETag). A lock is free when it's released or its
//!   lease has expired.
//! - **The bucket's clock, not the Mac's.** Every write follows a read, and
//!   times are taken from that answer's `Date` (`Bucket::get`), so a Mac with
//!   a wrong clock can't steal or keep a lock.
//! - **A 15-minute lease** (`LEASE_SECS`), renewed by whoever holds it.
//!   Renewing is a write on the ETag the holder last wrote, so a lapsed lock
//!   nobody took is quietly taken back, and one a teammate took is `Lost`.
//! - **Release keeps the object**, marked `released`, rather than deleting.
//!
//! The logic is `TeamLocks`, over a `Bucket` (a conditional get and put):
//! `s3::S3Bucket` for the real store, `FakeBucket` for tests.

// Settings › Team (ticket 03) and pipeline runs (ticket 05) will call this;
// remove once they do.
#![cfg_attr(not(test), allow(dead_code))]

pub mod s3;
mod sha256;

use serde::{Deserialize, Serialize};

/// How long a lock lasts after it was last taken or renewed.
pub const LEASE_SECS: i64 = 15 * 60;

/// What a lock object holds. Times are UTC, `2026-11-20T14:02:00Z`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Lock {
    /// The name teammates see (Settings › Team).
    pub holder: String,
    /// The pipeline's name, to say what the lock is held for.
    pub pipeline: String,
    pub pipeline_run_id: String,
    pub taken: String,
    pub renewed: String,
    pub expires: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub released: bool,
}

impl Lock {
    /// Released, or its lease ran out by `now` (the bucket's clock).
    pub fn is_free(&self, now: i64) -> bool {
        self.released || crate::runs::iso_seconds(&self.expires).is_none_or(|e| e <= now)
    }
}

/// Who is asking for a lock.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Claim {
    pub holder: String,
    pub pipeline: String,
    pub pipeline_run_id: String,
}

/// A lock this DevSpace holds: what it last wrote, and the ETag to write on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Lease {
    /// The object's name in the bucket (the key's hash, never the key).
    object: String,
    etag: String,
    pub lock: Lock,
}

/// What `TeamLocks::take` found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Taken {
    Got(Lease),
    /// A teammate (or another run) holds it.
    Held(Lock),
}

/// A lock object as read, and whether it's free by the bucket's clock.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Current {
    pub lock: Lock,
    pub free: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum LockError {
    #[error("Couldn't reach the team lock store: {0}")]
    Unreachable(String),
    /// Refused (403). On a lock that doesn't exist yet, it usually means the
    /// key lacks `s3:ListBucket` (S3 then says "denied" rather than "not found").
    #[error(
        "The team lock store refused the key ({0}). Check the access key, and that it has s3:ListBucket on the prefix."
    )]
    Denied(String),
    #[error("The team lock store answered {status}: {code}")]
    Store { status: u16, code: String },
    #[error("A team lock in the store isn't one DevSpace wrote.")]
    Unreadable,
    /// Someone else wrote the lock since this DevSpace last did.
    #[error("{} took the team lock at {}.", .0.holder, .0.taken)]
    Lost(Box<Lock>),
    #[error("Teammates kept taking the team lock at the same moment; try again.")]
    Contended,
    #[error("{0}")]
    Settings(String),
}

/// A conditional write's precondition.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Condition {
    /// Only if no object has that name (`If-None-Match: *`).
    Absent,
    /// Only if the object's ETag is still this (`If-Match`).
    Matches(String),
}

/// A read: the object (body and ETag) if there is one, and the bucket's time.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Got {
    pub object: Option<(Vec<u8>, String)>,
    /// Seconds since 1970, from the answer's `Date`.
    pub now: i64,
}

/// A conditional write's outcome.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Put {
    /// Written; the object's new ETag.
    Written(String),
    /// The condition didn't hold: someone else wrote first.
    Conflict,
}

/// The few calls the store makes.
pub trait Bucket {
    fn get(&self, object: &str) -> Result<Got, LockError>;
    fn put(&self, object: &str, body: &[u8], when: &Condition) -> Result<Put, LockError>;
}

/// Team locks over a bucket.
pub struct TeamLocks<B> {
    bucket: B,
    prefix: String,
}

/// How many times `take` reads again after losing a race before giving up.
const TAKE_TRIES: usize = 3;

impl<B: Bucket> TeamLocks<B> {
    /// `prefix` is the folder lock objects go in, ending in `/` (Terraform's
    /// `prefix`, `locks/` by default).
    pub fn new(bucket: B, prefix: &str) -> Self {
        TeamLocks {
            bucket,
            prefix: prefix.to_string(),
        }
    }

    fn object(&self, key: &str) -> String {
        format!("{}{}.json", self.prefix, sha256::hex(key.as_bytes()))
    }

    /// The lock on `key`, if one was ever written.
    pub fn read(&self, key: &str) -> Result<Option<Current>, LockError> {
        let got = self.bucket.get(&self.object(key))?;
        match got.object {
            None => Ok(None),
            Some((body, _)) => {
                let lock = parse(&body)?;
                Ok(Some(Current {
                    free: lock.is_free(got.now),
                    lock,
                }))
            }
        }
    }

    /// Takes the lock on `key` if it's free, or already this run's.
    pub fn take(&self, key: &str, claim: &Claim) -> Result<Taken, LockError> {
        let object = self.object(key);
        for _ in 0..TAKE_TRIES {
            let got = self.bucket.get(&object)?;
            let (when, taken) = match &got.object {
                None => (Condition::Absent, None),
                Some((body, etag)) => {
                    let lock = parse(body)?;
                    let ours = !lock.released
                        && lock.holder == claim.holder
                        && lock.pipeline_run_id == claim.pipeline_run_id;
                    if !ours && !lock.is_free(got.now) {
                        return Ok(Taken::Held(lock));
                    }
                    // This run's own lock keeps when it was first taken.
                    (Condition::Matches(etag.clone()), ours.then_some(lock.taken))
                }
            };
            let now = crate::agents::connect::iso_utc(got.now);
            let lock = Lock {
                holder: claim.holder.clone(),
                pipeline: claim.pipeline.clone(),
                pipeline_run_id: claim.pipeline_run_id.clone(),
                taken: taken.unwrap_or_else(|| now.clone()),
                renewed: now,
                expires: crate::agents::connect::iso_utc(got.now + LEASE_SECS),
                released: false,
            };
            if let Put::Written(etag) = self.bucket.put(&object, &body(&lock), &when)? {
                return Ok(Taken::Got(Lease { object, etag, lock }));
            }
            // A teammate wrote between the read and the write: look again.
        }
        Err(LockError::Contended)
    }

    /// Extends the lease by `LEASE_SECS` from now. Works on a lapsed lease
    /// too, as long as nobody took the lock since; if someone did, it's
    /// `Lost` with what they wrote.
    pub fn renew(&self, lease: &Lease) -> Result<Lease, LockError> {
        let got = self.bucket.get(&lease.object)?;
        match &got.object {
            Some((_, etag)) if *etag == lease.etag => {}
            Some((body, _)) => return Err(LockError::Lost(Box::new(parse(body)?))),
            // Gone (only the bucket's 30-day expiry deletes): nobody holds it.
            None => {}
        }
        let when = match got.object {
            Some(_) => Condition::Matches(lease.etag.clone()),
            None => Condition::Absent,
        };
        let lock = Lock {
            renewed: crate::agents::connect::iso_utc(got.now),
            expires: crate::agents::connect::iso_utc(got.now + LEASE_SECS),
            ..lease.lock.clone()
        };
        match self.bucket.put(&lease.object, &body(&lock), &when)? {
            Put::Written(etag) => Ok(Lease {
                object: lease.object.clone(),
                etag,
                lock,
            }),
            Put::Conflict => Err(self.lost(&lease.object)),
        }
    }

    /// Marks the lock released, if this DevSpace still holds it; if a
    /// teammate took it meanwhile, it's `Lost` and left as they wrote it.
    pub fn release(&self, lease: Lease) -> Result<(), LockError> {
        let lock = Lock {
            released: true,
            ..lease.lock
        };
        match self
            .bucket
            .put(&lease.object, &body(&lock), &Condition::Matches(lease.etag))?
        {
            Put::Written(_) => Ok(()),
            Put::Conflict => Err(self.lost(&lease.object)),
        }
    }

    /// The error for a write that lost: who holds the lock now.
    fn lost(&self, object: &str) -> LockError {
        match self.bucket.get(object) {
            Ok(Got {
                object: Some((body, _)),
                ..
            }) => match parse(&body) {
                Ok(lock) => LockError::Lost(Box::new(lock)),
                Err(e) => e,
            },
            Ok(_) => LockError::Contended,
            Err(e) => e,
        }
    }
}

fn parse(body: &[u8]) -> Result<Lock, LockError> {
    serde_json::from_slice(body).map_err(|_| LockError::Unreadable)
}

fn body(lock: &Lock) -> Vec<u8> {
    serde_json::to_vec(lock).unwrap_or_default()
}

/// A bucket in memory, for tests. Clones share the same objects and clock,
/// like two teammates' DevSpaces on one bucket.
#[cfg(test)]
#[derive(Clone, Default)]
pub struct FakeBucket {
    state: std::sync::Arc<std::sync::Mutex<FakeState>>,
}

#[cfg(test)]
#[derive(Default)]
struct FakeState {
    objects: std::collections::HashMap<String, (Vec<u8>, String)>,
    now: i64,
    writes: u64,
    /// Runs before the next put, as a teammate writing between our read and
    /// our write.
    before_put: Option<Box<dyn FnOnce() + Send>>,
}

#[cfg(test)]
impl FakeBucket {
    pub fn at(now: i64) -> Self {
        let bucket = FakeBucket::default();
        bucket.state.lock().unwrap().now = now;
        bucket
    }

    pub fn advance(&self, secs: i64) {
        self.state.lock().unwrap().now += secs;
    }

    pub fn before_next_put(&self, f: impl FnOnce() + Send + 'static) {
        self.state.lock().unwrap().before_put = Some(Box::new(f));
    }

    pub fn objects(&self) -> Vec<(String, Vec<u8>)> {
        let state = self.state.lock().unwrap();
        state
            .objects
            .iter()
            .map(|(k, (b, _))| (k.clone(), b.clone()))
            .collect()
    }
}

#[cfg(test)]
impl Bucket for FakeBucket {
    fn get(&self, object: &str) -> Result<Got, LockError> {
        let state = self.state.lock().unwrap();
        Ok(Got {
            object: state.objects.get(object).cloned(),
            now: state.now,
        })
    }

    fn put(&self, object: &str, body: &[u8], when: &Condition) -> Result<Put, LockError> {
        let hook = self.state.lock().unwrap().before_put.take();
        if let Some(hook) = hook {
            hook();
        }
        let mut state = self.state.lock().unwrap();
        let current = state.objects.get(object).map(|(_, etag)| etag.clone());
        let ok = match (when, current) {
            (Condition::Absent, None) => true,
            (Condition::Matches(want), Some(have)) => *want == have,
            _ => false,
        };
        if !ok {
            return Ok(Put::Conflict);
        }
        state.writes += 1;
        let etag = format!("\"{}\"", state.writes);
        state
            .objects
            .insert(object.to_string(), (body.to_vec(), etag.clone()));
        Ok(Put::Written(etag))
    }
}

#[cfg(test)]
mod tests;
