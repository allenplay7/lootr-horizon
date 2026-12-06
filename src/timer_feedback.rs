use crate::{
    api::{
        AttachmentCodec, AttachmentError, AttachmentType, Compound, Holder, PlayerRef, ServerHost,
        Tag, Text,
    },
    lifecycle::{Timer, TimerNotice},
};

static MUTED: AttachmentType<bool> = AttachmentType {
    namespace: "lootr",
    name: "timer_notices_muted",
    default: || false,
    codec: Some(AttachmentCodec {
        encode: |muted| Ok([("muted".into(), Tag::Byte(i8::from(*muted)))].into()),
        decode: decode_muted,
    }),
    copy_on_death: true,
    sync: false,
};

fn decode_muted(data: &Compound) -> Result<bool, AttachmentError> {
    match (data.len(), data.get(&"muted".into())) {
        (1, Some(Tag::Byte(0))) => Ok(false),
        (1, Some(Tag::Byte(1))) => Ok(true),
        _ => Err(AttachmentError::Decode),
    }
}

fn holder(player: PlayerRef) -> Holder {
    Holder::Player(player.uuid())
}

pub(crate) fn preference(
    host: &mut dyn ServerHost,
    player: PlayerRef,
    enabled: Option<bool>,
) -> Result<bool, AttachmentError> {
    if let Some(enabled) = enabled {
        MUTED.set(host.attachments(), holder(player), !enabled)?;
        return Ok(enabled);
    }
    Ok(!MUTED
        .get_existing(host.attachments(), holder(player))?
        .unwrap_or(false))
}

fn message(notice: TimerNotice) -> (&'static str, Option<i64>) {
    match notice {
        TimerNotice::Started(Timer::Refresh, seconds) => {
            ("lootr.message.refresh_start", Some(seconds))
        }
        TimerNotice::Ongoing(Timer::Refresh, seconds) => {
            ("lootr.message.refresh_in", Some(seconds))
        }
        TimerNotice::Complete(Timer::Refresh) => ("lootr.message.refreshed", None),
        TimerNotice::Started(Timer::Decay, seconds) => ("lootr.message.decay_start", Some(seconds)),
        TimerNotice::Ongoing(Timer::Decay, seconds) => ("lootr.message.decay_in", Some(seconds)),
        TimerNotice::Complete(Timer::Decay) => ("lootr.message.decayed", None),
    }
}

fn payload(
    host: &mut dyn ServerHost,
    player: PlayerRef,
    notice: Option<TimerNotice>,
) -> Option<Text> {
    let notice = notice?;
    if preference(host, player, None) != Ok(true) {
        return None;
    }
    let (key, seconds) = message(notice);
    let args = seconds
        .into_iter()
        .map(|n| Text::literal(n.to_string()))
        .collect();
    Some(Text::translate(key, args))
}

pub(crate) fn send(host: &mut dyn ServerHost, player: PlayerRef, notice: Option<TimerNotice>) {
    if let Some(text) = payload(host, player, notice) {
        // A direct player message, not shared chat or a block update packet.
        let _ = player.action_bar(host, text);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::{prelude::PlayersHost, testing::FakeHost};

    #[test]
    fn strict_codec_preserves_both_explicit_values_without_a_sync_policy() {
        let codec = MUTED.codec.as_ref().unwrap();
        for muted in [false, true] {
            assert_eq!((codec.decode)(&(codec.encode)(&muted).unwrap()), Ok(muted));
        }
        assert_eq!(decode_muted(&Compound::new()), Err(AttachmentError::Decode));
        assert_eq!(
            decode_muted(&[("muted".into(), Tag::Byte(-1))].into()),
            Err(AttachmentError::Decode),
        );
    }

    #[test]
    fn absent_preference_does_not_write_and_muting_only_changes_payloads() {
        let mut host = FakeHost::new();
        host.join(1, 71);
        let player = host.player(1).unwrap();
        // FakeHost uses a single map for all holders. Live tests exercise isolation.
        assert_eq!(holder(player), Holder::Player(1));
        let notice = Some(TimerNotice::Started(Timer::Refresh, 7));
        let expected = Text::translate("lootr.message.refresh_start", vec![Text::literal("7")]);
        assert_eq!(preference(&mut host, player, None), Ok(true));
        assert_eq!(payload(&mut host, player, notice), Some(expected.clone()));
        assert_eq!(MUTED.has(&mut host.attachments, holder(player)), Ok(false));
        assert_eq!(preference(&mut host, player, Some(false)), Ok(false));
        assert_eq!(payload(&mut host, player, notice), None);
        assert_eq!(preference(&mut host, player, Some(true)), Ok(true));
        assert_eq!(payload(&mut host, player, None), None);
        assert_eq!(payload(&mut host, player, notice), Some(expected));
    }

    #[test]
    fn all_notices_have_translations_and_only_countdowns_take_an_argument() {
        let lang: crate::api::serde_json::Value =
            crate::api::serde_json::from_str(include_str!("../assets/lootr/lang/en_us.json"))
                .unwrap();
        for t in [Timer::Refresh, Timer::Decay] {
            for (notice, argument) in [
                (TimerNotice::Started(t, 7), Some(7)),
                (TimerNotice::Ongoing(t, 2), Some(2)),
                (TimerNotice::Complete(t), None),
            ] {
                let (key, seconds) = message(notice);
                let translated = lang[key].as_str().unwrap();
                assert_eq!(seconds, argument);
                assert_eq!(
                    translated.matches("%s").count(),
                    usize::from(argument.is_some())
                );
            }
        }
    }
}
