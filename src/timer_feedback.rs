use crate::{
    api::{PlayerRef, ServerHost, Text},
    lifecycle::{Timer, TimerNotice},
};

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

pub(crate) fn send(host: &mut dyn ServerHost, player: PlayerRef, notice: Option<TimerNotice>) {
    let Some(notice) = notice else {
        return;
    };
    let (key, seconds) = message(notice);
    let args = seconds
        .into_iter()
        .map(|n| Text::literal(n.to_string()))
        .collect();
    // A direct player message, not shared chat or a block update packet.
    let _ = player.action_bar(host, Text::translate(key, args));
}

#[cfg(test)]
mod tests {
    use super::*;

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
