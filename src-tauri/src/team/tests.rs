use super::*;

const KEY: &str = "figma-to-jira/chill_frontend";
const START: i64 = 1_795_000_000;

fn claim(holder: &str, run: &str) -> Claim {
    Claim {
        holder: holder.into(),
        pipeline: "Figma to Jira Tickets".into(),
        pipeline_run_id: run.into(),
    }
}

/// Two teammates' DevSpaces on one bucket.
fn two() -> (FakeBucket, TeamLocks<FakeBucket>, TeamLocks<FakeBucket>) {
    let bucket = FakeBucket::at(START);
    let a = TeamLocks::new(bucket.clone(), "locks/");
    let b = TeamLocks::new(bucket.clone(), "locks/");
    (bucket, a, b)
}

fn got(taken: Taken) -> Lease {
    match taken {
        Taken::Got(lease) => lease,
        Taken::Held(lock) => panic!("held by {}", lock.holder),
    }
}

fn held(taken: Taken) -> Lock {
    match taken {
        Taken::Held(lock) => lock,
        Taken::Got(_) => panic!("expected the lock to be held"),
    }
}

#[test]
fn a_free_key_is_taken_and_a_teammate_sees_who_holds_it() {
    let (_, a, b) = two();
    let lease = got(a.take(KEY, &claim("Sam", "r1")).unwrap());
    assert_eq!(lease.lock.holder, "Sam");
    assert_eq!(lease.lock.expires, connect_iso(START + LEASE_SECS));

    let lock = held(b.take(KEY, &claim("Alex", "r2")).unwrap());
    assert_eq!(lock.holder, "Sam");
    assert_eq!(lock.pipeline_run_id, "r1");

    let current = b.read(KEY).unwrap().unwrap();
    assert!(!current.free);
    assert_eq!(b.read("another/key").unwrap(), None);
}

#[test]
fn two_takers_at_once_only_one_wins() {
    let (bucket, a, b) = two();
    // Alex's take lands between Sam's read (nothing there) and Sam's write.
    let b_bucket = b;
    let winner = std::sync::Arc::new(std::sync::Mutex::new(None));
    let w = winner.clone();
    bucket.before_next_put(move || {
        *w.lock().unwrap() = Some(b_bucket.take(KEY, &claim("Alex", "r2")).unwrap());
    });
    let lock = held(a.take(KEY, &claim("Sam", "r1")).unwrap());
    assert_eq!(lock.holder, "Alex");
    let alex = winner.lock().unwrap().take().unwrap();
    assert_eq!(got(alex).lock.holder, "Alex");
}

#[test]
fn an_expired_lock_is_taken_over_and_its_holder_has_lost_it() {
    let (bucket, a, b) = two();
    let sam = got(a.take(KEY, &claim("Sam", "r1")).unwrap());

    bucket.advance(LEASE_SECS - 1);
    held(b.take(KEY, &claim("Alex", "r2")).unwrap());

    bucket.advance(1);
    let alex = got(b.take(KEY, &claim("Alex", "r2")).unwrap());
    assert_eq!(alex.lock.taken, connect_iso(START + LEASE_SECS));

    match a.renew(&sam) {
        Err(LockError::Lost(lock)) => assert_eq!(lock.holder, "Alex"),
        other => panic!("expected Lost, got {other:?}"),
    }
    match a.release(sam) {
        Err(LockError::Lost(lock)) => assert_eq!(lock.holder, "Alex"),
        other => panic!("expected Lost, got {other:?}"),
    }
    // Alex still holds it.
    assert_eq!(b.read(KEY).unwrap().unwrap().lock.holder, "Alex");
}

#[test]
fn two_takers_of_an_expired_lock_only_one_wins() {
    let (bucket, a, b) = two();
    let c = TeamLocks::new(bucket.clone(), "locks/");
    got(a.take(KEY, &claim("Sam", "r1")).unwrap());
    bucket.advance(LEASE_SECS + 60);

    let alex = std::sync::Arc::new(std::sync::Mutex::new(None));
    let slot = alex.clone();
    bucket.before_next_put(move || {
        *slot.lock().unwrap() = Some(b.take(KEY, &claim("Alex", "r2")).unwrap());
    });
    // Kim read the expired lock's ETag; Alex's write changed it first.
    let lock = held(c.take(KEY, &claim("Kim", "r3")).unwrap());
    assert_eq!(lock.holder, "Alex");
    got(alex.lock().unwrap().take().unwrap());
}

#[test]
fn a_renew_on_a_lost_etag_is_lost() {
    let (bucket, a, b) = two();
    let sam = got(a.take(KEY, &claim("Sam", "r1")).unwrap());
    bucket.advance(LEASE_SECS + 1);
    // Alex takes the lapsed lock between Sam's read and Sam's renewing write.
    bucket.before_next_put(move || {
        got(b.take(KEY, &claim("Alex", "r2")).unwrap());
    });
    match a.renew(&sam) {
        Err(LockError::Lost(lock)) => assert_eq!(lock.holder, "Alex"),
        other => panic!("expected Lost, got {other:?}"),
    }
}

#[test]
fn renewing_moves_the_lease_on_by_the_buckets_clock() {
    let (bucket, a, _) = two();
    let lease = got(a.take(KEY, &claim("Sam", "r1")).unwrap());
    bucket.advance(5 * 60);
    let renewed = a.renew(&lease).unwrap();
    assert_eq!(renewed.lock.taken, lease.lock.taken);
    assert_eq!(renewed.lock.renewed, connect_iso(START + 5 * 60));
    assert_eq!(
        renewed.lock.expires,
        connect_iso(START + 5 * 60 + LEASE_SECS)
    );
    // The old lease's ETag is spent.
    assert!(matches!(a.renew(&lease), Err(LockError::Lost(_))));
}

#[test]
fn a_lapsed_lock_nobody_took_is_taken_back() {
    let (bucket, a, b) = two();
    let lease = got(a.take(KEY, &claim("Sam", "r1")).unwrap());
    // The laptop slept for an hour; a teammate looked but didn't take it.
    bucket.advance(60 * 60);
    assert!(b.read(KEY).unwrap().unwrap().free);
    let back = a.renew(&lease).unwrap();
    assert_eq!(back.lock.expires, connect_iso(START + 60 * 60 + LEASE_SECS));
    held(b.take(KEY, &claim("Alex", "r2")).unwrap());
}

#[test]
fn a_released_lock_is_free_at_once_and_kept() {
    let (bucket, a, b) = two();
    let lease = got(a.take(KEY, &claim("Sam", "r1")).unwrap());
    a.release(lease).unwrap();
    let current = b.read(KEY).unwrap().unwrap();
    assert!(current.free);
    assert!(current.lock.released);
    assert_eq!(bucket.objects().len(), 1);
    let alex = got(b.take(KEY, &claim("Alex", "r2")).unwrap());
    assert!(!alex.lock.released);
}

#[test]
fn a_run_taking_its_own_lock_again_keeps_it() {
    let (bucket, a, _) = two();
    let first = got(a.take(KEY, &claim("Sam", "r1")).unwrap());
    bucket.advance(60);
    // The coordinator restarted and lost its lease: the same run takes it.
    let again = got(a.take(KEY, &claim("Sam", "r1")).unwrap());
    assert_eq!(again.lock.taken, first.lock.taken);
    // Another of Sam's runs doesn't.
    held(a.take(KEY, &claim("Sam", "r9")).unwrap());
}

#[test]
fn the_object_is_named_by_the_keys_hash_and_never_holds_the_key() {
    let (bucket, a, _) = two();
    got(a.take(KEY, &claim("Sam", "r1")).unwrap());
    let objects = bucket.objects();
    let (name, body) = &objects[0];
    assert_eq!(*name, format!("locks/{}.json", sha256::hex(KEY.as_bytes())));
    let text = String::from_utf8(body.clone()).unwrap();
    assert!(!text.contains("chill_frontend"));
    assert!(!name.contains("chill_frontend"));
    let fields: serde_json::Map<String, serde_json::Value> = serde_json::from_str(&text).unwrap();
    let mut keys: Vec<&str> = fields.keys().map(String::as_str).collect();
    keys.sort_unstable();
    assert_eq!(
        keys,
        [
            "expires",
            "holder",
            "pipeline",
            "pipelineRunId",
            "renewed",
            "taken"
        ]
    );
}

#[test]
fn an_object_devspace_didnt_write_is_unreadable() {
    let bucket = FakeBucket::at(START);
    let object = format!("locks/{}.json", sha256::hex(KEY.as_bytes()));
    bucket
        .put(&object, b"not json", &Condition::Absent)
        .unwrap();
    let locks = TeamLocks::new(bucket, "locks/");
    assert_eq!(locks.read(KEY), Err(LockError::Unreadable));
    assert_eq!(
        locks.take(KEY, &claim("Sam", "r1")),
        Err(LockError::Unreadable)
    );
}

fn connect_iso(secs: i64) -> String {
    crate::agents::connect::iso_utc(secs)
}

/// Against a real bucket: set DEVSPACE_TEAM_BUCKET, DEVSPACE_TEAM_REGION,
/// DEVSPACE_TEAM_ACCESS_KEY and DEVSPACE_TEAM_SECRET (and optionally
/// DEVSPACE_TEAM_ENDPOINT, DEVSPACE_TEAM_PREFIX), then
/// `cargo test --manifest-path src-tauri/Cargo.toml real_team_locks -- --ignored --nocapture`.
/// It takes, renews and releases a lock on a made-up key; nothing else is touched.
#[test]
#[ignore]
fn real_team_locks() {
    let var = |name: &str| std::env::var(name).unwrap_or_default();
    let settings = s3::S3Settings {
        bucket: var("DEVSPACE_TEAM_BUCKET"),
        region: var("DEVSPACE_TEAM_REGION"),
        endpoint: var("DEVSPACE_TEAM_ENDPOINT"),
        access_key: var("DEVSPACE_TEAM_ACCESS_KEY"),
        secret: var("DEVSPACE_TEAM_SECRET"),
    };
    let prefix = Some(var("DEVSPACE_TEAM_PREFIX"))
        .filter(|p| !p.is_empty())
        .unwrap_or_else(|| "locks/".into());
    let open =
        |s: s3::S3Settings| TeamLocks::new(s3::S3Bucket::new(s, "curl".into()).unwrap(), &prefix);
    let a = open(settings);
    let b = open(s3::S3Settings {
        bucket: var("DEVSPACE_TEAM_BUCKET"),
        region: var("DEVSPACE_TEAM_REGION"),
        endpoint: var("DEVSPACE_TEAM_ENDPOINT"),
        access_key: var("DEVSPACE_TEAM_ACCESS_KEY"),
        secret: var("DEVSPACE_TEAM_SECRET"),
    });
    let key = format!("devspace-test/{}", crate::home::now_secs());

    assert_eq!(a.read(&key).unwrap(), None, "a new key has no lock");
    println!("read a missing lock: ok (ListBucket is allowed)");
    let lease = got(a.take(&key, &claim("test-a", "run-a")).unwrap());
    println!("took: expires {}", lease.lock.expires);
    let lock = held(b.take(&key, &claim("test-b", "run-b")).unwrap());
    assert_eq!(lock.holder, "test-a");
    println!("a second taker sees it held");
    let renewed = a.renew(&lease).unwrap();
    println!("renewed: expires {}", renewed.lock.expires);
    assert!(matches!(a.renew(&lease), Err(LockError::Lost(_))));
    println!("a renew on a spent ETag is lost");
    a.release(renewed).unwrap();
    got(b.take(&key, &claim("test-b", "run-b")).unwrap());
    println!("released, and taken by the second taker");
}
