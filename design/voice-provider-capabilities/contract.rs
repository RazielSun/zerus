//! Executable design for provider.voice 1.0. No recordings or live agents.
//! The host supplies verified facts. Only the host can execute a decision.

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Profile {
    machine: &'static str,
    id: &'static str,
    revision: u64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Target {
    machine: &'static str,
    provider: &'static str,
    account: &'static str,
    conversation: &'static str,
    run: &'static str,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct AudioChannel {
    // Supplied by the transport owner after binding the live connection to the target.
    target: Target,
    generation: u64,
    model: &'static str,
    // Opaque identity of the effective endpoint and transport version, including overrides.
    destination: &'static str,
    input_modalities: &'static [&'static str],
    audio_item_supported: bool,
    receipt_supported: bool,
}

// Evidence held by the host. A client item echo or a model list cannot grant this.
#[derive(Clone, Copy)]
struct Qualification {
    target: Target,
    destination: &'static str,
    model: &'static str,
}

#[derive(Clone, Copy)]
struct Session {
    target: Target,
    channel: Option<AudioChannel>,
    qualified: Option<Qualification>,
    speech: Option<Profile>,
    direct_consent: bool,
    idle: bool,
    eligible: bool,
}

struct Extension {
    id: &'static str,
    voice_major: u16,
    // An adapter sees protocol facts only. It receives no audio, keys or send handle.
    direct: Option<fn(&[&str]) -> bool>,
}

mod codex {
    use super::*;
    pub(super) const EXTENSION: Extension = Extension {
        id: "provider.codex",
        voice_major: 1,
        direct: Some(|modalities| modalities.contains(&"audio")),
    };
}

mod claude {
    use super::*;
    pub(super) const EXTENSION: Extension = Extension {
        id: "provider.claude",
        voice_major: 1,
        direct: None,
    };
}

const EXTENSIONS: &[Extension] = &[codex::EXTENSION, claude::EXTENSION];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Choice {
    Auto,
    Direct,
    Profile(Profile),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Route {
    Transcribe(Profile),
    Direct(AudioChannel),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Hold {
    ExistingBehavior,
    ChooseProfile,
    DirectUnavailable,
    Blocked,
    Changed,
    AlreadyOffered,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Preview {
    target: Target,
    route: Route,
}

fn resolve(registry: &[Extension], session: Session, choice: Choice) -> Result<Preview, Hold> {
    if !session.eligible {
        return Err(Hold::Blocked);
    }
    let target = session.target;
    let adapter = registry
        .iter()
        .find(|a| a.id == target.provider && a.voice_major == 1)
        .ok_or(match choice {
            Choice::Direct => Hold::DirectUnavailable,
            _ => Hold::ExistingBehavior,
        })?;
    let direct = || {
        let accepts = adapter.direct?;
        let proof = session.qualified?;
        session.channel.filter(|ch| {
            session.direct_consent
                && ch.target == target
                && proof.target == target
                && !ch.destination.is_empty()
                && proof.destination == ch.destination
                && proof.model == ch.model
                && ch.audio_item_supported
                && ch.receipt_supported
                && !ch.model.is_empty()
                && accepts(ch.input_modalities)
        })
    };
    let route = match choice {
        Choice::Profile(pin) if Some(pin) == session.speech => Route::Transcribe(pin),
        Choice::Profile(_) => return Err(Hold::Changed),
        Choice::Direct => Route::Direct(direct().ok_or(Hold::DirectUnavailable)?),
        Choice::Auto => match direct() {
            Some(channel) => Route::Direct(channel),
            None => Route::Transcribe(session.speech.ok_or(Hold::ChooseProfile)?),
        },
    };
    Ok(Preview { target, route })
}

// Model of a single atomic admission. Production uses the existing durable
// voice row, request fingerprint, compare-and-set revision and receipt journal.
struct Recording {
    preview: Preview,
    offered: bool,
}

impl Recording {
    fn reserve(&mut self, now: Session) -> Result<Route, Hold> {
        if self.offered {
            return Err(Hold::AlreadyOffered);
        }
        let choice = match self.preview.route {
            Route::Direct(_) => Choice::Direct,
            Route::Transcribe(pin) => Choice::Profile(pin),
        };
        let fresh = resolve(EXTENSIONS, now, choice)?;
        if fresh != self.preview {
            return Err(Hold::Changed);
        }
        if matches!(fresh.route, Route::Direct(_)) && !now.idle {
            return Err(Hold::Blocked);
        }
        self.offered = true;
        Ok(fresh.route)
    }
}

mod fixture {
    use super::*;
    pub(super) const PROFILE: Profile = Profile {
        machine: "speech-host",
        id: "local",
        revision: 3,
    };
    pub(super) const TARGET: Target = Target {
        machine: "session-host",
        provider: "provider.codex",
        account: "example",
        conversation: "conversation",
        run: "run",
    };
    pub(super) const CHANNEL: AudioChannel = AudioChannel {
        target: TARGET,
        generation: 1,
        destination: "fixture-v1",
        model: "gpt-6.3-astra",
        input_modalities: &["text", "audio"],
        audio_item_supported: true,
        receipt_supported: true,
    };
    pub(super) const QUALIFIED: Qualification = Qualification {
        target: TARGET,
        destination: CHANNEL.destination,
        model: CHANNEL.model,
    };
    pub(super) const SESSION: Session = Session {
        target: TARGET,
        channel: Some(CHANNEL),
        qualified: Some(QUALIFIED),
        speech: Some(PROFILE),
        direct_consent: true,
        idle: true,
        eligible: true,
    };
}

// Only the isolated terminal demo uses this binary. Its loopback fixture
// is the sole qualified destination. No account data enters the process.
#[cfg(not(test))]
fn main() {
    use fixture::*;
    let mut args = std::env::args().skip(1);
    let model_matches = args.next().as_deref() == Some(CHANNEL.model);
    let fixture = args.next().as_deref() == Some("fixture");
    let audio = args.any(|input| input == "audio");
    let session = Session {
        channel: Some(AudioChannel {
            input_modalities: if audio { &["audio"] } else { &[] },
            ..CHANNEL
        }),
        qualified: (fixture && model_matches).then_some(QUALIFIED),
        ..SESSION
    };
    let mut recording = Recording {
        preview: resolve(EXTENSIONS, session, Choice::Auto).unwrap(),
        offered: false,
    };
    match recording.reserve(session).unwrap() {
        Route::Direct(_) => println!("direct"),
        Route::Transcribe(_) => println!("transcribe"),
    }
}

#[cfg(test)]
mod tests {
    use super::{fixture::*, *};

    fn preview(s: Session) -> Recording {
        Recording {
            preview: resolve(EXTENSIONS, s, Choice::Auto).unwrap(),
            offered: false,
        }
    }

    #[test]
    fn codex_uses_audio_without_a_speech_installation_when_all_proofs_exist() {
        let s = Session {
            speech: None,
            ..SESSION
        };
        assert_eq!(preview(s).reserve(s), Ok(Route::Direct(CHANNEL)));
    }

    #[test]
    fn a_terminal_unsupported_model_or_missing_consent_cannot_receive_audio() {
        for s in [
            Session {
                channel: None,
                ..SESSION
            },
            Session {
                direct_consent: false,
                ..SESSION
            },
            Session {
                channel: Some(AudioChannel {
                    input_modalities: &["text"],
                    ..CHANNEL
                }),
                ..SESSION
            },
            Session {
                channel: Some(AudioChannel {
                    input_modalities: &[],
                    ..CHANNEL
                }),
                ..SESSION
            },
            Session {
                channel: Some(AudioChannel {
                    receipt_supported: false,
                    ..CHANNEL
                }),
                ..SESSION
            },
            Session {
                channel: Some(AudioChannel {
                    audio_item_supported: false,
                    ..CHANNEL
                }),
                ..SESSION
            },
            Session {
                target: Target {
                    account: "other",
                    ..TARGET
                },
                ..SESSION
            },
        ] {
            assert_eq!(preview(s).reserve(s), Ok(Route::Transcribe(PROFILE)));
            assert_eq!(
                resolve(EXTENSIONS, s, Choice::Direct),
                Err(Hold::DirectUnavailable)
            );
        }
    }

    #[test]
    fn advertised_audio_and_a_receipt_cannot_qualify_a_gateway() {
        for s in [
            Session {
                qualified: None,
                ..SESSION
            },
            Session {
                channel: Some(AudioChannel {
                    destination: "other-gateway",
                    ..CHANNEL
                }),
                ..SESSION
            },
            Session {
                qualified: Some(Qualification {
                    model: "previous",
                    ..QUALIFIED
                }),
                ..SESSION
            },
            Session {
                qualified: Some(Qualification {
                    target: Target {
                        account: "other",
                        ..TARGET
                    },
                    ..QUALIFIED
                }),
                ..SESSION
            },
        ] {
            assert_eq!(preview(s).reserve(s), Ok(Route::Transcribe(PROFILE)));
            assert_eq!(
                resolve(EXTENSIONS, s, Choice::Direct),
                Err(Hold::DirectUnavailable)
            );
            let mut r = preview(SESSION);
            assert_eq!(r.reserve(s), Err(Hold::DirectUnavailable));
            assert!(!r.offered);
        }
        let switched = Session {
            channel: Some(AudioChannel {
                destination: "also-qualified",
                ..CHANNEL
            }),
            qualified: Some(Qualification {
                destination: "also-qualified",
                ..QUALIFIED
            }),
            ..SESSION
        };
        assert_eq!(preview(SESSION).reserve(switched), Err(Hold::Changed));
    }

    #[test]
    fn claude_uses_the_speech_extension_or_holds_the_preview() {
        let target = Target {
            provider: "provider.claude",
            ..TARGET
        };
        let s = Session {
            target,
            channel: Some(AudioChannel { target, ..CHANNEL }),
            qualified: Some(Qualification {
                target,
                ..QUALIFIED
            }),
            ..SESSION
        };
        assert_eq!(preview(s).reserve(s), Ok(Route::Transcribe(PROFILE)));
        assert_eq!(
            resolve(EXTENSIONS, s, Choice::Direct),
            Err(Hold::DirectUnavailable)
        );
        assert_eq!(
            resolve(EXTENSIONS, Session { speech: None, ..s }, Choice::Auto),
            Err(Hold::ChooseProfile)
        );
    }

    #[test]
    fn missing_or_incompatible_slots_preserve_existing_behavior() {
        for registry in [
            &[][..],
            &[Extension {
                voice_major: 2,
                ..codex::EXTENSION
            }][..],
        ] {
            assert_eq!(
                resolve(registry, SESSION, Choice::Auto),
                Err(Hold::ExistingBehavior)
            );
            assert_eq!(
                resolve(registry, SESSION, Choice::Direct),
                Err(Hold::DirectUnavailable)
            );
        }
        assert_eq!(EXTENSIONS.len(), 2);
    }

    #[test]
    fn another_extension_can_opt_in_without_bypassing_host_checks() {
        let registry = [Extension {
            id: "provider.fixture",
            voice_major: 1,
            direct: Some(|_| true),
        }];
        let target = Target {
            provider: "provider.fixture",
            ..TARGET
        };
        let channel = AudioChannel { target, ..CHANNEL };
        let session = Session {
            target,
            channel: Some(channel),
            qualified: Some(Qualification {
                target,
                ..QUALIFIED
            }),
            ..SESSION
        };
        assert_eq!(
            resolve(EXTENSIONS, session, Choice::Auto),
            Err(Hold::ExistingBehavior)
        );
        assert_eq!(
            resolve(&registry, session, Choice::Auto).unwrap().route,
            Route::Direct(channel)
        );
        let unsupported = AudioChannel {
            receipt_supported: false,
            ..channel
        };
        let session = Session {
            channel: Some(unsupported),
            ..session
        };
        assert_eq!(
            resolve(&registry, session, Choice::Direct),
            Err(Hold::DirectUnavailable)
        );
    }

    #[test]
    fn explicit_profile_wins_and_a_new_capability_cannot_redirect_a_preview() {
        assert_eq!(
            resolve(EXTENSIONS, SESSION, Choice::Profile(PROFILE))
                .unwrap()
                .route,
            Route::Transcribe(PROFILE)
        );
        let mut r = preview(Session {
            channel: None,
            ..SESSION
        });
        assert_eq!(
            r.reserve(Session {
                speech: Some(Profile {
                    revision: 4,
                    ..PROFILE
                }),
                ..SESSION
            }),
            Err(Hold::Changed)
        );
        assert_eq!(r.reserve(SESSION), Ok(Route::Transcribe(PROFILE)));
    }

    #[test]
    fn changes_after_preview_never_select_another_destination() {
        let mut r = preview(SESSION);
        for s in [
            Session {
                channel: None,
                ..SESSION
            },
            Session {
                target: Target {
                    run: "different",
                    ..TARGET
                },
                ..SESSION
            },
            Session {
                target: Target {
                    conversation: "different",
                    ..TARGET
                },
                ..SESSION
            },
            Session {
                direct_consent: false,
                ..SESSION
            },
            Session {
                eligible: false,
                ..SESSION
            },
            Session {
                channel: Some(AudioChannel {
                    generation: 2,
                    ..CHANNEL
                }),
                ..SESSION
            },
            Session {
                channel: Some(AudioChannel {
                    model: "fixture-b",
                    ..CHANNEL
                }),
                ..SESSION
            },
        ] {
            assert!(r.reserve(s).is_err());
            assert!(!r.offered);
        }
    }

    #[test]
    fn busy_waits_and_a_lost_reply_cannot_cause_a_second_offer() {
        let mut r = preview(SESSION);
        assert_eq!(
            r.reserve(Session {
                idle: false,
                ..SESSION
            }),
            Err(Hold::Blocked)
        );
        assert_eq!(r.reserve(SESSION), Ok(Route::Direct(CHANNEL)));
        assert_eq!(r.reserve(SESSION), Err(Hold::AlreadyOffered));
        assert_eq!(
            r.reserve(Session {
                channel: None,
                ..SESSION
            }),
            Err(Hold::AlreadyOffered)
        );
    }
}
