//! Native strings (tray menu, toasts). The web UI has its own dictionary in ui/i18n.js.

pub fn t(lang: &str, key: &str) -> &'static str {
    let pl = lang == "pl";
    match key {
        "open" => if pl { "Otwórz Orbit Moments" } else { "Open Orbit Moments" },
        "save" => if pl { "Zapisz klip" } else { "Save clip" },
        "pause" => if pl { "Wstrzymaj bufor" } else { "Pause buffer" },
        "record-start" => if pl { "Rozpocznij nagrywanie" } else { "Start recording" },
        "record-stop" => if pl { "Zatrzymaj nagrywanie" } else { "Stop recording" },
        "quit" => if pl { "Zakończ" } else { "Quit" },
        "clip-saved" => if pl { "Klip zapisany" } else { "Clip saved" },
        "clip-failed" => if pl { "Nie udało się zapisać klipu" } else { "Couldn't save the clip" },
        "buffer-off" => if pl { "Bufor jest wstrzymany" } else { "Replay buffer is paused" },
        "buffer-off-body" => if pl { "Włącz bufor w Orbit Moments, aby zapisywać klipy" } else { "Turn the buffer on in Orbit Moments to save clips" },
        "buffer-empty" => if pl { "Bufor jeszcze się zapełnia" } else { "The buffer is still filling" },
        "rec-started" => if pl { "Nagrywanie rozpoczęte" } else { "Recording started" },
        "rec-saved" => if pl { "Nagranie zapisane" } else { "Recording saved" },
        "tip-running" => if pl { "Orbit Moments — bufor działa" } else { "Orbit Moments — replay buffer on" },
        "tip-paused" => if pl { "Orbit Moments — bufor wstrzymany" } else { "Orbit Moments — replay buffer paused" },
        "tip-recording" => if pl { "Orbit Moments — nagrywanie" } else { "Orbit Moments — recording" },
        "seconds" => if pl { "s" } else { "s" },
        "screenshot" => if pl { "Zrzut ekranu" } else { "Take screenshot" },
        "shot-saved" => if pl { "Zrzut ekranu zapisany" } else { "Screenshot saved" },
        "shot-failed" => if pl { "Nie udało się zrobić zrzutu" } else { "Couldn't take the screenshot" },
        "game-buffer" => if pl { "Bufor włączony dla gry" } else { "Replay buffer on for" },
        _ => "",
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn every_key_has_both_languages() {
        for k in ["open", "save", "pause", "record-start", "record-stop", "quit", "clip-saved", "clip-failed", "buffer-off", "buffer-off-body", "buffer-empty", "rec-started", "rec-saved", "tip-running", "tip-paused", "tip-recording", "screenshot", "shot-saved", "shot-failed", "game-buffer"] {
            assert!(!super::t("pl", k).is_empty(), "{k}");
            assert!(!super::t("en", k).is_empty(), "{k}");
        }
    }
}
