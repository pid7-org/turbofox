use std::time::Instant;
use turbofox::{CapacityHint, TurboCfg, TurboFox};

#[test]
fn issue_6_mixed_40k_lookup_cache() {
    let dir = tempfile::tempdir().expect("tempdir");
    let cfg = TurboCfg::manual(dir.path())
        .with_lookup_cache(true)
        .with_capacity_hint(CapacityHint::new().with_kv(128_000, 16, 128));

    let db = TurboFox::create(cfg).expect("create");

    let total: usize = 40_000;
    let first_end = 1_000;
    let mid_start = 19_500;
    let mid_end = 20_500;
    let last_start = total - 1_000;

    let mut first_ns = 0u128;
    let mut mid_ns = 0u128;
    let mut last_ns = 0u128;

    let big_val = vec![0x42u8; 60_000];
    let mut big_count = 0usize;

    db.set(b"inv:doc", b"12345").expect("initial inv:doc set");

    let total_t0 = Instant::now();
    for i in 0..total {
        let key = format!("k:{i:06}");
        let val: Vec<u8>;
        let val_ref: &[u8] = if big_count < 25 && i > 0 && i % 1_500 == 0 {
            big_count += 1;
            &big_val
        } else {
            let len = 32 + (i * 13) % (512 - 32 + 1);
            val = vec![(i & 0xff) as u8; len];
            &val
        };

        let t0 = Instant::now();
        db.set(key.as_bytes(), val_ref).expect("bulk set");
        let dt = t0.elapsed().as_nanos();

        if i < first_end {
            first_ns += dt;
        } else if i >= mid_start && i < mid_end {
            mid_ns += dt;
        } else if i >= last_start {
            last_ns += dt;
        }
    }

    let total_ms = total_t0.elapsed().as_secs_f64() * 1_000.0;
    let first_us = first_ns as f64 / 1_000.0 / 1_000.0;
    let mid_us = mid_ns as f64 / 1_000.0 / 1_000.0;
    let last_us = last_ns as f64 / 1_000.0 / 1_000.0;
    let ratio = last_us / first_us;
    println!(
        "issue_6_40k (us/call): first_1k={first_us:.2}, mid_1k={mid_us:.2}, \
         last_1k={last_us:.2}, ratio={ratio:.1}x, total={total_ms:.1}ms"
    );

    #[cfg(not(debug_assertions))]
    assert!(
        last_us < first_us * 20.0,
        "possible O(N) regression: first_1k={first_us:.2}us, last_1k={last_us:.2}us ({ratio:.1}x)"
    );

    db.sync().expect("sync");

    db.set(b"inv:doc", b"67890").expect("overwrite inv:doc");
    db.set(b"inv:doc", b"67890").expect("same-bytes overwrite inv:doc");
    assert_eq!(db.get(b"inv:doc").expect("get inv:doc").as_deref(), Some(b"67890".as_slice()));
}

#[test]
fn issue_6_no_lookup_cache() {
    let dir = tempfile::tempdir().expect("tempdir");
    let cfg = TurboCfg::manual(dir.path())
        .with_lookup_cache(false)
        .with_capacity_hint(CapacityHint::new().with_kv(32_000, 16, 128));

    let db = TurboFox::create(cfg).expect("create");

    let total: usize = 10_000;
    let big_val = vec![0x42u8; 60_000];
    let mut big_count = 0usize;

    db.set(b"inv:doc", b"12345").expect("initial inv:doc set");

    for i in 0..total {
        let key = format!("k:{i:06}");
        let val: Vec<u8>;
        let val_ref: &[u8] = if big_count < 10 && i > 0 && i % 900 == 0 {
            big_count += 1;
            &big_val
        } else {
            let len = 32 + (i * 13) % (512 - 32 + 1);
            val = vec![(i & 0xff) as u8; len];
            &val
        };
        db.set(key.as_bytes(), val_ref).expect("bulk set");
    }

    db.sync().expect("sync");
    db.set(b"inv:doc", b"67890").expect("overwrite inv:doc");
    db.set(b"inv:doc", b"67890").expect("same-bytes overwrite inv:doc");
    assert_eq!(db.get(b"inv:doc").expect("get inv:doc").as_deref(), Some(b"67890".as_slice()));
}

#[test]
fn issue_6_identical_overwrite_small_and_reopen() {
    let dir = tempfile::tempdir().expect("tempdir");
    let cfg = TurboCfg::manual(dir.path()).with_lookup_cache(true);
    let db = TurboFox::create(cfg).expect("create");

    db.set(b"inv:doc", b"12345").expect("initial set");
    let t_before = db.set(b"inv:doc", b"12345").expect("identical overwrite before sync");
    assert!(t_before.is_durable());
    assert!(t_before.wait().is_ok());
    assert_eq!(db.get(b"inv:doc").expect("get before sync").as_deref(), Some(b"12345".as_slice()));

    db.sync().expect("sync");
    let t_after = db.set(b"inv:doc", b"12345").expect("identical overwrite after sync");
    assert!(t_after.is_durable());
    assert!(t_after.wait().is_ok());
    assert_eq!(db.get(b"inv:doc").expect("get after sync").as_deref(), Some(b"12345".as_slice()));

    drop(db);
    let reopen_cfg = TurboCfg::manual(dir.path()).with_lookup_cache(true);
    let db = TurboFox::open(reopen_cfg).expect("reopen");
    let t_reopen = db.set(b"inv:doc", b"12345").expect("identical overwrite after reopen");
    assert!(t_reopen.is_durable());
    assert!(t_reopen.wait().is_ok());
    assert_eq!(db.get(b"inv:doc").expect("get after reopen").as_deref(), Some(b"12345".as_slice()));
}

#[test]
fn issue_6_identical_overwrite_spanned_and_transitions() {
    let dir = tempfile::tempdir().expect("tempdir");
    let cfg = TurboCfg::manual(dir.path()).with_lookup_cache(true);
    let db = TurboFox::create(cfg).expect("create");

    let big = vec![0xABu8; 60_000];
    let small = b"67890";

    db.set(b"inv:big", &big).expect("initial big set");
    let t_before = db.set(b"inv:big", &big).expect("identical big overwrite before sync");
    assert!(t_before.is_durable());
    assert_eq!(db.get(b"inv:big").expect("get big before sync").as_deref(), Some(big.as_slice()));

    db.sync().expect("sync");
    let t_after = db.set(b"inv:big", &big).expect("identical big overwrite after sync");
    assert!(t_after.is_durable());
    assert_eq!(db.get(b"inv:big").expect("get big after sync").as_deref(), Some(big.as_slice()));

    // Spanned -> small -> identical small
    db.set(b"inv:big", small).expect("big to small");
    db.set(b"inv:big", small).expect("identical small after shrink");
    assert_eq!(db.get(b"inv:big").expect("get small").as_deref(), Some(small.as_slice()));

    // Small -> spanned -> identical spanned
    db.set(b"inv:big", &big).expect("small to big");
    db.set(b"inv:big", &big).expect("identical big after grow");
    assert_eq!(db.get(b"inv:big").expect("get big again").as_deref(), Some(big.as_slice()));
}
