//! Darwin has no directory traversal through /dev/fd/N. Split the operation
//! by write target. Each Git process gets exactly one writable working
//! directory through fchdir. The linkage is published through openat on held
//! objects. Never run reset --hard via a re-resolved gitfile.
use super::{owned_metadata, Owned, Result};
use crate::state::repositories::directory::Directory;
use std::path::Path;
use std::time::Instant;

pub(super) fn check(read: &dyn Fn(&[&str]) -> Result<String>, destination: &Path) -> Result<()> {
    // The administrative layout below is Git's files layout. Never fabricate
    // a files HEAD in a reftable repository or copy a partial sparse checkout.
    let keys = read(&["config", "--name-only", "--list", "-z"])?;
    let per_checkout = keys
        .split('\0')
        .any(|k| k.eq_ignore_ascii_case("extensions.worktreeconfig"));
    let custom = per_checkout
        && read(&["config", "--worktree", "--name-only", "--list", "-z"])?
            .split('\0')
            .any(|k| {
                !k.is_empty()
                    && !k.eq_ignore_ascii_case("core.bare")
                    && !k.eq_ignore_ascii_case("core.worktree")
            });
    if custom
        || read(&["rev-parse", "--show-ref-format"])? != "files"
        || keys.split('\0').any(|key| {
            ["extensions.relativeworktrees", "core.sparsecheckout"]
                .iter()
                .any(|name| key.eq_ignore_ascii_case(name))
        })
    {
        return Err("Background creation needs Git with the files ref format and standard worktree settings. Use an existing checkout for this repository.".into());
    }
    // A missing directory can still have a live or locked registration.
    let trees = read(&["worktree", "list", "--porcelain", "-z"])?;
    if trees
        .split('\0')
        .filter_map(|line| line.strip_prefix("worktree "))
        .any(|path| Path::new(path) == destination)
    {
        return Err(
            "Git already has a registration for this folder. Review its worktrees first.".into(),
        );
    }
    Ok(())
}

pub(super) fn checkout(
    owned: &Owned<'_>,
    destination: &Directory,
    common: &Directory,
    branch: &str,
    head: &str,
    deadline: Instant,
) -> Result<Option<Directory>> {
    let left = || {
        deadline
            .saturating_duration_since(Instant::now())
            .as_secs()
            .max(1)
    };
    let verify = || -> Result<()> {
        common.verify()?;
        destination.verify()?;
        owned.source.verify()?;
        owned.parent.verify()?;
        if owned
            .control
            .cancelled
            .load(std::sync::atomic::Ordering::Acquire)
        {
            return Err("Worktree creation stopped".into());
        }
        Ok(())
    };
    verify()?;
    #[cfg(test)]
    super::hook(&super::BEFORE_OWNED_CHECKOUT);
    // Git owns ref creation and collision checks. Only the pinned common
    // directory can receive this write. A subsequent error keeps the branch.
    owned.git(
        common,
        &["--git-dir=.", "branch", "--no-track", branch, head],
        left(),
    )?;
    verify()?;
    let worktrees = common.ensure_child("worktrees")?;
    let id = match std::fs::symlink_metadata(worktrees.path.join("-")) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => "-".to_owned(),
        _ => format!("zerus-{}", uuid::Uuid::new_v4()),
    };
    let entry = worktrees.create(&id, &format!(".zerus-entry-{}", uuid::Uuid::new_v4()))?;
    verify()?;
    // Only new names are published. Keep every partial result for review.
    entry.write_new(
        "gitdir",
        format!("{}\n", destination.path.join(".git").display()).as_bytes(),
    )?;
    entry.write_new("commondir", b"../..\n")?;
    entry.write_new("HEAD", format!("ref: refs/heads/{branch}\n").as_bytes())?;
    destination.write_new(
        ".git",
        format!("gitdir: {}\n", entry.path.display()).as_bytes(),
    )?;
    verify()?;
    let verify_links = || -> Result<()> {
        verify()?;
        entry.verify()?;
        if owned_metadata(destination, common, branch)?.object()? != entry.object()? {
            return Err("Worktree entry changed during creation".into());
        }
        Ok(())
    };
    verify_links()?;

    // read-tree without -u writes only ./index inside the held entry. In
    // particular it cannot write an index to a replacement at entry.path.
    owned.git(
        &entry,
        &[
            "--git-dir=.",
            "--work-tree=.",
            "read-tree",
            "--reset",
            "--no-recurse-submodules",
            head,
        ],
        left(),
    )?;
    verify()?;
    entry.verify()?;
    #[cfg(test)]
    super::hook(&super::BEFORE_OWNED_TREE);
    let zero = "0".repeat(head.len());
    for args in [
        &["--work-tree=.", "checkout-index", "--all"][..],
        &[
            "--work-tree=.",
            "hook",
            "run",
            "--ignore-missing",
            "post-checkout",
            "--",
            &zero,
            head,
            "1",
        ][..],
    ] {
        // checkout-index without -u reads the index but never updates it.
        // Changes to the working tree are relative to the pinned destination.
        verify_links()?;
        owned.git(destination, args, left())?;
        verify_links()?;
    }
    if owned.git(destination, &["rev-parse", "--verify", "HEAD"], 5)?
        != format!("{head}\n").as_bytes()
    {
        return Err("The worktree branch changed during checkout".into());
    }
    verify_links()?;
    Ok(Some(entry))
}
