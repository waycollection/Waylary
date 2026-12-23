//! Finding photos by what's said about them.

/// What was typed, as single words.
pub fn words(typed: &str) -> Vec<String> {
    typed.to_lowercase().split(|letter: char| !letter.is_alphanumeric()).filter(|word| !word.is_empty()).map(String::from).collect()
}

/// Whether each word begins one of the text's, which is in lower case already.
pub fn is_found(words: &[String], text: &str) -> bool {
    words.iter().all(|word| text.match_indices(word.as_str()).any(|(at, _)| text[..at].chars().next_back().is_none_or(|before| !before.is_alphanumeric())))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_are_found_by_how_they_begin() {
        let text = "img_2024.jpg camera tuesday 22 december 2026 today video videos";
        for typed in ["", "dec", "Camera", "22 dec", "december 22", "VIDEO", "2024", "  today, camera "] {
            assert!(is_found(&words(typed), text), "{typed}");
        }
        for typed in ["amera", "22 january", "camera x", "026"] {
            assert!(!is_found(&words(typed), text), "{typed}");
        }
    }

    #[test]
    fn other_letters_work_too() {
        assert!(is_found(&words("ÜBER"), "das ist über alles") && is_found(&words("صور"), "ألبوم صور") && !is_found(&words("ber"), "über"));
    }
}
