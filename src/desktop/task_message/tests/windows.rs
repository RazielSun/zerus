use super::super::staging::{self, Effect, Expected, Roots};
use super::reference_original::original;
use std::{
    fs,
    time::{Duration, Instant},
};
use zerus_client_core::desktop::task_message::{review::Observation, staging::stage};

fn fresh() -> (tempfile::TempDir, Roots) {
    zerus_windows_private::own_new_files().unwrap();
    let scratch = tempfile::tempdir().unwrap();
    let path = scratch.path().canonicalize().unwrap().join("desktop");
    drop(zerus_windows_private::directory(&path, true).unwrap());
    let roots = Roots::open(&path).unwrap();
    (scratch, roots)
}
fn deadline() -> Instant {
    Instant::now() + Duration::from_secs(10)
}

#[test]
fn the_exact_reference_is_prepared_once_and_removed_only_by_original_handle() {
    let (_temp, roots) = fresh();
    let bytes = vec![42; 150_000];
    let (verified, blobs, stdin) = original(&[bytes.clone(), bytes]);
    let views: Vec<_> = blobs.iter().map(Vec::as_slice).collect();
    let id = &verified.plan.request_id;
    let _client = stage(roots.staging.path(), id, &views).unwrap();
    assert!(stage(roots.staging.path(), id, &views).is_err());
    let prepared = staging::prepare(&roots, &verified, deadline()).unwrap();
    assert_eq!(prepared.staged.len(), 1);
    let input = prepared.input;
    let actual = super::super::child::Stdin::File(&input.file, input.bytes)
        .to_vec()
        .unwrap();
    assert_eq!(actual, stdin.as_bytes());
    assert!(matches!(
        staging::prepare(&roots, &verified, deadline()),
        Err(staging::EXISTS)
    ));
    staging::remove_staged(&roots, id, &prepared.staged).unwrap();
    let expected = Expected {
        identity: input.identity,
        sha256: input.sha256,
        bytes: input.bytes,
    };
    assert!(staging::remove_input(&roots, id, &expected, &input.file, Instant::now()).is_err());
    staging::remove_input(&roots, id, &expected, &input.file, deadline()).unwrap();
    assert!(!roots.inputs.path().join(id).exists());
}

#[test]
fn replacement_is_retained_and_charge_release_requires_a_fresh_bounded_review() {
    let (_temp, roots) = fresh();
    let (verified, blobs, stdin) = original(&[vec![13; 10_000]]);
    let views: Vec<_> = blobs.iter().map(Vec::as_slice).collect();
    let id = &verified.plan.request_id;
    let _client = stage(roots.staging.path(), id, &views).unwrap();
    let input = staging::prepare(&roots, &verified, deadline())
        .unwrap()
        .input;
    let expected = Expected {
        identity: input.identity,
        sha256: input.sha256,
        bytes: input.bytes,
    };
    let slot = roots.inputs.path().join(id);
    let other = roots.inputs.path().join(uuid::Uuid::new_v4().to_string());
    fs::rename(&slot, &other).unwrap();
    fs::write(&slot, &stdin).unwrap();
    assert!(staging::remove_input(&roots, id, &expected, &input.file, deadline()).is_err());
    assert_eq!(fs::read(&slot).unwrap(), stdin.as_bytes());
    drop(input.file);
    let Observation::Present { version } = staging::observe(&roots, id) else {
        panic!("missing private slot")
    };
    let remove = |live| {
        staging::remove_reviewed(
            &roots,
            id,
            version,
            expected.bytes,
            &expected.sha256,
            &|| live,
            deadline(),
        )
    };
    assert!(matches!(
        remove(false),
        Effect::Kept(staging::REVIEW_STOPPED)
    ));
    assert!(matches!(remove(true), Effect::Removed(_)));
    let absent = || {
        staging::release_reviewed(
            &roots,
            id,
            expected.bytes,
            &expected.sha256,
            &|| true,
            deadline(),
        )
    };
    assert!(matches!(absent(), Effect::Kept(staging::REVIEW_ELSEWHERE)));
    fs::remove_file(other).unwrap();
    assert!(matches!(absent(), Effect::Gone));
}

#[test]
fn altered_linked_and_multi_stream_attachments_are_refused() {
    let (_temp, roots) = fresh();
    let (verified, blobs, _) = original(&[vec![1; 10_000]]);
    let views: Vec<_> = blobs.iter().map(Vec::as_slice).collect();
    let id = &verified.plan.request_id;
    let client = stage(roots.staging.path(), id, &views).unwrap();
    let path = roots
        .staging
        .path()
        .join(id)
        .join(&verified.references[0].sha256);
    let link = roots.staging.path().join("other");
    fs::hard_link(&path, &link).unwrap();
    assert!(staging::prepare(&roots, &verified, deadline()).is_err());
    fs::remove_file(&link).unwrap();
    fs::write(&path, vec![2; 10_000]).unwrap();
    assert!(matches!(
        staging::prepare(&roots, &verified, deadline()),
        Err(staging::MISMATCH)
    ));
    fs::write(&path, views[0]).unwrap();
    fs::write(format!("{}:extra", path.display()), "more").unwrap();
    assert!(staging::prepare(&roots, &verified, deadline()).is_err());
    assert!(client.remove().is_err());
    assert!(path.exists());
    assert!(!staging::input_exists(&roots, id).unwrap());
}
