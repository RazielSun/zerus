//! Trusted, statically linked implementation of the Teams slot. Replace this
//! binding as a unit: forwarding policy, command execution and background
//! effects must agree on the same implementation. No manifest selects it.
use crate::{cli, config::Config};
#[cfg(any(target_os = "linux", target_os = "macos"))]
use {crate::platform, std::sync::Arc};

type Selected = super::teams::AgentTeams;

pub(super) trait TeamsServiceV1 {
    const ID: &'static str;
    const COMMAND: &'static str;

    /// The host applies local-only and person-only routing before dispatch.
    fn mutation(args: &[String]) -> bool;
    fn dispatch(config: &Config, args: &[String], dry: bool) -> cli::Result<i32>;

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    type Worker: BackgroundV1;

    /// Runs at process entry, before ordinary CLI routing or preview checks.
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    fn adopt_custody() -> Result<(), String>;
}

const _: () = assert!(!Selected::ID.is_empty() && !Selected::COMMAND.is_empty());
pub(crate) const COMMAND: &str = Selected::COMMAND;

pub(crate) fn mutation(args: &[String]) -> bool {
    Selected::mutation(args)
}

pub(crate) fn dispatch(config: &Config, args: &[String], dry: bool) -> cli::Result<i32> {
    Selected::dispatch(config, args, dry)
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(crate) fn adopt_custody() -> Result<(), String> {
    Selected::adopt_custody()
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(super) type Worker = <Selected as TeamsServiceV1>::Worker;

/// Only the host commits fleet events. A rejected event can withdraw a
/// previously held lease but can never grant a new one.
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(super) enum FleetUpdate<'a> {
    Applied(&'a super::fleet::FleetEvent),
    Rejected(&'a super::fleet::FleetEvent),
}

/// Service-thread callbacks must stay bounded. Keep the owner lock until all
/// admitted work has physically ended, including after a stop request.
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(super) trait BackgroundV1 {
    fn new(config: &Config, epoch: &str, owner: Arc<platform::FileLock>) -> Self;
    fn fleet(&mut self, update: FleetUpdate<'_>);
    fn poll(&mut self);
    fn request_stop(&mut self);
    fn drained(&mut self) -> bool;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_registration_matches_the_workspace_and_person_only_route() {
        let desktop = include_str!("../../client/src/extensions/registry.ts");
        assert!(desktop.contains(&format!("AGENT_TEAMS_ID = \"{}\"", Selected::ID)));
        assert_eq!(COMMAND, "team");
        assert!(cli::PERSON_ONLY_FORWARDED.contains(&COMMAND));
    }

    #[test]
    fn forwarding_uses_the_registered_command_grammar() {
        for (command, writer) in [
            ("preview --json status", false),
            ("--json preview on", true),
            ("catalog import", true),
            ("catalog show", false),
            ("template --json remove", true),
            ("template list", false),
            ("create", true),
            ("status", false),
            ("add-member --json", true),
        ] {
            let args = command
                .split_whitespace()
                .map(str::to_owned)
                .collect::<Vec<_>>();
            assert_eq!(mutation(&args), writer, "{command}");
        }
    }
}
