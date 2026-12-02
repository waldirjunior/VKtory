//! Diagnostics (`VICTORY_IMAGE_WATCH`; off by default): words of the title's
//! image, logged once a second, for what a launch's own counters say (how
//! much of its streaming memory it uses, whether an allocation failed) where
//! two launches end up with different pictures.
//!
//! `VICTORY_IMAGE_WATCH=used=98d26d8:8,failed=98d26d0:1`: a name, the offset
//! in the image (hexadecimal) and the bytes (1, 2, 4 or 8).
//! Owner: victory-hle diagnostics; removal: not planned (diagnostic, off by default).

use std::time::Duration;

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Word {
    name: String,
    offset: usize,
    bytes: usize,
}

pub(crate) static WATCH: crate::env::Switch<Vec<Word>> =
    crate::env::Switch::new("VICTORY_IMAGE_WATCH", Vec::new, parse_words);

/// Parses `VICTORY_IMAGE_WATCH` entries (`name=hex[:1|2|4|8],...`), rejecting
/// malformed entries loudly (AGENTS.md rule 2).
fn parse_words(text: &str) -> Result<Vec<Word>, String> {
    if text.is_empty() {
        return Err("expected comma-separated name=hex[:1|2|4|8] entries".to_owned());
    }
    text.split(',')
        .map(|part| {
            let part = part.trim();
            if part.is_empty() {
                return Err("empty watch entry".to_owned());
            }
            let (name, rest) = part
                .split_once('=')
                .ok_or_else(|| format!("entry {part:?}: expected name=offset[:bytes]"))?;
            let name = name.trim();
            if name.is_empty() {
                return Err(format!("entry {part:?}: missing name"));
            }
            let (offset, bytes) = rest.split_once(':').unwrap_or((rest, "8"));
            let hex = offset.trim();
            let hex = hex
                .strip_prefix("0x")
                .or_else(|| hex.strip_prefix("0X"))
                .unwrap_or(hex);
            let offset = usize::from_str_radix(hex, 16)
                .map_err(|_| format!("entry {part:?}: invalid hex offset"))?;
            let bytes = bytes
                .trim()
                .parse()
                .ok()
                .filter(|n| matches!(n, 1 | 2 | 4 | 8))
                .ok_or_else(|| format!("entry {part:?}: bytes must be 1, 2, 4, or 8"))?;
            Ok(Word {
                name: name.to_owned(),
                offset,
                bytes,
            })
        })
        .collect()
}

/// `word` of the image at `base`; `None` if it cannot be read.
fn read(base: usize, word: &Word) -> Option<u64> {
    use windows_sys::Win32::System::Diagnostics::Debug::ReadProcessMemory;
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    let mut value = [0u8; 8];
    // SAFETY: the kernel copies at most eight bytes into `value`, and fails
    // where there is nothing to read.
    let ok = unsafe {
        ReadProcessMemory(
            GetCurrentProcess(),
            (base + word.offset) as *const _,
            value.as_mut_ptr().cast(),
            word.bytes,
            std::ptr::null_mut(),
        )
    };
    (ok != 0).then(|| u64::from_le_bytes(value))
}

/// Starts watching the image at `base`, if asked for.
pub(crate) fn start(base: usize) {
    let words = WATCH.get().as_slice();
    if base == 0 || words.is_empty() {
        return;
    }
    static STARTED: std::sync::Once = std::sync::Once::new();
    STARTED.call_once(|| {
        let _ = std::thread::Builder::new().name("victory-image-watch".into()).spawn(move || {
            let mut last = Vec::new();
            loop {
                std::thread::sleep(Duration::from_secs(1));
                let now: Vec<Option<u64>> = words.iter().map(|word| read(base, word)).collect();
                if now == last {
                    continue;
                }
                let values: Vec<String> = words
                    .iter()
                    .zip(&now)
                    .map(|(word, value)| match value {
                        Some(value) => format!("{}={value:#x}", word.name),
                        None => format!("{}=?", word.name),
                    })
                    .collect();
                tracing::info!("the title's image: {}", values.join(" "));
                last = now;
            }
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_are_read_where_they_are_named() {
        let all = parse_words("used=98d26d8:8, failed = 0x10:1, default_size = 0X20").unwrap();
        assert_eq!(all.len(), 3);
        assert_eq!(
            (all[0].name.as_str(), all[0].offset, all[0].bytes),
            ("used", 0x98d_26d8, 8)
        );
        assert_eq!(
            (all[1].name.as_str(), all[1].offset, all[1].bytes),
            ("failed", 0x10, 1)
        );
        assert_eq!(
            (all[2].name.as_str(), all[2].offset, all[2].bytes),
            ("default_size", 0x20, 8)
        );
        assert_eq!(
            WATCH.parse_raw(Err(std::env::VarError::NotPresent)),
            Ok(Vec::new())
        );
        for bad in [
            "",
            "   ",
            "odd=3:3",
            "none",
            "=10:4",
            "bad=xyz:8",
            "used=10:8,",
            "used=0x0x10:8",
        ] {
            let err = WATCH.parse_raw(Ok(bad.into())).unwrap_err();
            assert!(err.contains("VICTORY_IMAGE_WATCH"), "bad {bad:?}: {err}");
        }
        let memory = [0x11u8, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77, 0x88];
        let word = |offset, bytes| Word { name: String::new(), offset, bytes };
        let base = memory.as_ptr() as usize;
        assert_eq!(read(base, &word(0, 4)), Some(0x4433_2211));
        assert_eq!(read(base, &word(2, 1)), Some(0x33));
        assert_eq!(read(8, &word(0, 8)), None);
    }
}
