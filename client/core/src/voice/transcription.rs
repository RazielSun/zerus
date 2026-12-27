//! Headless speech jobs. A caller chooses one advertised, revision-bound
//! profile and keeps the request ID across restarts. No composer or session.
use super::{audio, reply, speech_invocation, MAX_PCM_BYTES, MAX_REPLY_BYTES, SAMPLE_RATE};
use crate::{run, ComputerId};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::io::Cursor;
use std::path::Path;
use std::time::{Duration, Instant};
use uuid::Uuid;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Provider {
    pub machine_id: String,
    pub computer: String,
    pub profile_id: String,
    pub name: String,
    pub adapter: String,
    pub profile_revision: u64,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Failure {
    InvalidAudio,
    TooLong,
    Unavailable,
    Changed,
    Cancelled,
    NoSpeech,
}

fn call(hgs: &Path, payload: &Value) -> Result<Value, Failure> {
    let inv = speech_invocation(&ComputerId::local(), payload);
    let exit =
        run::run_limited(hgs, &inv, &[], MAX_REPLY_BYTES).map_err(|_| Failure::Unavailable)?;
    reply(exit, true)
        .map(Value::Object)
        .map_err(|_| Failure::Unavailable)
}

pub fn providers(hgs: &Path) -> Result<Vec<Provider>, Failure> {
    let data = call(hgs, &json!({"action":"draft_profiles"}))?;
    let computers = data["computers"].as_array().ok_or(Failure::Unavailable)?;
    let mut result = Vec::new();
    for host in computers {
        let Some(machine) = host["machine_id"]
            .as_str()
            .filter(|s| Uuid::try_parse(s).is_ok_and(|id| !id.is_nil() && id.to_string() == *s))
        else {
            continue;
        };
        let Some(computer) = host["name"]
            .as_str()
            .filter(|n| !n.is_empty() && n.len() <= 256)
        else {
            continue;
        };
        for profile in host["profiles"].as_array().into_iter().flatten() {
            let Some(revision) = profile["profile_revision"]
                .as_u64()
                .filter(|n| (1..=9_007_199_254_740_991).contains(n))
            else {
                continue;
            };
            let Some(id) = profile["id"].as_str().filter(|id| {
                !id.is_empty()
                    && id.len() <= 64
                    && id
                        .bytes()
                        .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
            }) else {
                continue;
            };
            let Some(adapter @ ("gigaam" | "openai_http")) = profile["adapter"].as_str() else {
                continue;
            };
            if profile["available"] != true {
                continue;
            }
            result.push(Provider {
                machine_id: machine.into(),
                computer: computer.into(),
                profile_id: id.into(),
                name: profile["name"]
                    .as_str()
                    .filter(|s| !s.is_empty() && s.len() <= 256)
                    .unwrap_or(id)
                    .into(),
                adapter: adapter.into(),
                profile_revision: revision,
            });
            if result.len() >= 128 {
                return Ok(result);
            }
        }
    }
    Ok(result)
}

/// Decode one Telegram-style Ogg Opus stream. Opus pre-skip and the final
/// granule position are always measured at 48 kHz, even for 16 kHz output.
pub fn decode_ogg(bytes: &[u8]) -> Result<Vec<u8>, Failure> {
    decode_bounded(bytes, MAX_PCM_BYTES / 2)
}

fn decode_bounded(bytes: &[u8], max_samples: usize) -> Result<Vec<u8>, Failure> {
    use Failure::InvalidAudio;
    if !bytes.starts_with(b"OggS") || bytes.len() > crate::attachments::MAX_ATTACHMENT_BYTES {
        return Err(InvalidAudio);
    }
    let mut reader = ogg::reading::PacketReader::new(Cursor::new(bytes));
    let head = reader.read_packet_expected().map_err(|_| InvalidAudio)?;
    if !head.first_in_stream()
        || head.data.len() < 19
        || !head.data.starts_with(b"OpusHead\x01")
        || !matches!(head.data[9], 1 | 2)
        || head.data[18] != 0
    {
        return Err(InvalidAudio);
    }
    let skip = usize::from(u16::from_le_bytes([head.data[10], head.data[11]])).div_ceil(3);
    let serial = head.stream_serial();
    let tags = reader.read_packet_expected().map_err(|_| InvalidAudio)?;
    if tags.stream_serial() != serial || !tags.data.starts_with(b"OpusTags") {
        return Err(InvalidAudio);
    }
    let mut decoder = opus_decoder::OpusDecoder::new(SAMPLE_RATE, 1).map_err(|_| InvalidAudio)?;
    let mut frame = vec![0i16; decoder.max_frame_size_per_channel()];
    let mut pcm = Vec::new();
    let mut samples = 0;
    loop {
        let packet = reader.read_packet_expected().map_err(|_| InvalidAudio)?;
        if packet.stream_serial() != serial
            || packet.first_in_stream()
            || packet.data.is_empty()
            || packet.data.len() > 65_536
        {
            return Err(InvalidAudio);
        }
        let count = decoder
            .decode(&packet.data, &mut frame, false)
            .map_err(|_| InvalidAudio)?;
        let mut end = samples + count;
        if packet.last_in_stream() {
            let last = usize::try_from(packet.absgp_page() / 3).map_err(|_| InvalidAudio)?;
            if last < samples || last > end {
                return Err(InvalidAudio);
            }
            end = last;
        }
        if end.saturating_sub(skip) > max_samples {
            return Err(Failure::TooLong);
        }
        let start = skip.saturating_sub(samples).min(end - samples);
        pcm.extend(
            frame[start..end - samples]
                .iter()
                .flat_map(|x| x.to_le_bytes()),
        );
        samples = end;
        if packet.last_in_stream() {
            if pcm.len() < 3200 || reader.read_packet().map_err(|_| InvalidAudio)?.is_some() {
                return Err(InvalidAudio);
            }
            return Ok(pcm);
        }
    }
}

/// Pass no PCM to recover a reserved job. Only query its status, even if
/// the original submission cannot be confirmed.
pub fn transcribe(
    hgs: &Path,
    provider: &Provider,
    request: &str,
    pcm: Option<&[u8]>,
    active: impl Fn() -> bool,
) -> Result<String, Failure> {
    run_job(provider, request, pcm, active, |payload| call(hgs, payload))
}

fn run_job(
    provider: &Provider,
    request: &str,
    pcm: Option<&[u8]>,
    active: impl Fn() -> bool,
    mut exchange: impl FnMut(&Value) -> Result<Value, Failure>,
) -> Result<String, Failure> {
    let mut submit = pcm.map(|bytes| json!({
        "action":"draft_submit", "machine_id": provider.machine_id, "profile_id":provider.profile_id,
        "profile_revision":provider.profile_revision, "request_id":request,"audio": audio(bytes)
    }));
    let status = json!({"action":"draft_status","machine_id":provider.machine_id,"job_id":request});
    let deadline = Instant::now() + Duration::from_secs(120);
    loop {
        if !active() || Instant::now() >= deadline {
            if submit.is_none() {
                let _ = exchange(
                    &json!({"action":"draft_cancel","machine_id":provider.machine_id,"job_id":request}),
                );
            }
            return Err(Failure::Cancelled);
        }
        let response = match submit.take() {
            // A lost submission receipt can only be resolved by status.
            Some(payload) => exchange(&payload).or_else(|_| exchange(&status))?,
            None => exchange(&status)?,
        };
        if response["job_id"] != request {
            return Err(Failure::Unavailable);
        }
        match response["state"].as_str() {
            Some("queued" | "running") => std::thread::sleep(Duration::from_millis(650)),
            Some("completed") => {
                return response["text"]
                    .as_str()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned)
                    .ok_or(Failure::NoSpeech)
            }
            _ if response["error_code"] == "profile_revision_conflict" => {
                return Err(Failure::Changed)
            }
            _ => return Err(Failure::Unavailable),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ogg::writing::{
        PacketWriteEndInfo::{EndPage, EndStream, NormalPacket},
        PacketWriter,
    };

    fn provider() -> Provider {
        Provider {
            machine_id: Uuid::new_v4().to_string(),
            computer: "studio".into(),
            profile_id: "preferred".into(),
            name: "Speech".into(),
            adapter: "gigaam".into(),
            profile_revision: 7,
        }
    }

    #[test]
    fn lost_receipt_can_only_query_the_pinned_job() {
        let p = provider();
        let id = Uuid::new_v4().to_string();
        let mut actions = Vec::new();
        let result = run_job(
            &p,
            &id,
            Some(&[1, 2]),
            || true,
            |body| {
                assert_eq!(body["machine_id"], p.machine_id);
                actions.push(body["action"].as_str().unwrap().to_string());
                if body["action"] == "draft_submit" {
                    assert_eq!(body["profile_revision"], 7);
                    assert_eq!(body["profile_id"], "preferred");
                    assert_eq!(body["request_id"], id);
                    return Err(Failure::Unavailable);
                }
                assert!(body.get("audio").is_none());
                assert_eq!(body["job_id"], id);
                Ok(json!({"state":"completed","job_id":id,"text":" hello "}))
            },
        );
        assert_eq!(result.unwrap(), "hello");
        assert_eq!(actions, ["draft_submit", "draft_status"]);
    }

    #[test]
    fn never_use_another_jobs_transcript_or_change_provider_on_failure() {
        let p = provider();
        let id = Uuid::new_v4().to_string();
        for (response, expected) in [
            (
                json!({"state":"completed","job_id":"other","text":"wrong"}),
                Failure::Unavailable,
            ),
            (
                json!({"state":"completed","job_id":id,"text":" "}),
                Failure::NoSpeech,
            ),
            (
                json!({"state":"failed","job_id":id,"error_code":"profile_revision_conflict"}),
                Failure::Changed,
            ),
        ] {
            let result = run_job(
                &p,
                &id,
                None,
                || true,
                |body| {
                    assert_eq!(body["action"], "draft_status");
                    Ok(response.clone())
                },
            );
            assert_eq!(result, Err(expected));
        }
        assert_eq!(
            run_job(
                &p,
                &id,
                Some(&[1, 2]),
                || false,
                |_| panic!("disabled before upload")
            ),
            Err(Failure::Cancelled)
        );
    }

    fn silence(frames: u64) -> Vec<u8> {
        let mut bytes = Vec::new();
        let mut w = PacketWriter::new(&mut bytes);
        let mut head = b"OpusHead\x01\x01".to_vec();
        head.extend_from_slice(&312_u16.to_le_bytes());
        head.extend_from_slice(&48000_u32.to_le_bytes());
        head.extend_from_slice(&[0, 0, 0]);
        w.write_packet(head, 3, EndPage, 0).unwrap();
        w.write_packet(b"OpusTags\0\0\0\0\0\0\0\0".to_vec(), 3, EndPage, 0)
            .unwrap();
        for n in 1..=frames {
            let last = n == frames;
            w.write_packet(
                vec![0xf8, 0xff, 0xfe],
                3,
                if last { EndStream } else { NormalPacket },
                960 * n - if last { 48 } else { 0 },
            )
            .unwrap();
        }
        drop(w);
        bytes
    }

    #[test]
    fn trims_preroll_and_trailing_padding_at_the_output_sample_rate() {
        let bytes = silence(10);
        let pcm = decode_ogg(&bytes).unwrap();
        assert_eq!(pcm.len(), (960 * 10 - 312 - 48) / 3 * 2);
        assert!(pcm.iter().all(|b| *b == 0));
    }

    #[test]
    fn bounds_real_duration_and_rejects_truncated_or_chained_streams() {
        let bytes = silence(10);
        for bad in [
            &bytes[..bytes.len() - 1],
            &[bytes.clone(), bytes.clone()].concat(),
            b"not an audio stream",
        ] {
            assert_eq!(decode_ogg(bad), Err(Failure::InvalidAudio));
        }
        assert_eq!(decode_bounded(&silence(11), 3200), Err(Failure::TooLong));
    }
}
