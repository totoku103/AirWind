use eframe::egui::{TextBuffer, text::CharIndex};
use std::{net::Ipv4Addr, ops::Range};

pub fn valid(value: &str) -> bool {
    value.parse::<Ipv4Addr>().is_ok()
}

pub struct Input<'a>(pub &'a mut String);

impl TextBuffer for Input<'_> {
    fn type_id(&self) -> std::any::TypeId {
        std::any::TypeId::of::<Input<'static>>()
    }
    fn is_mutable(&self) -> bool {
        true
    }
    fn as_str(&self) -> &str {
        self.0
    }
    fn insert_text(&mut self, text: &str, char_index: CharIndex) -> usize {
        let filtered: String = text
            .chars()
            .filter(|c| c.is_ascii_digit() || *c == '.')
            .collect();
        let mut candidate = self.0.clone();
        candidate.insert_text(&filtered, char_index);
        let parts: Vec<_> = candidate.split('.').collect();
        if parts.len() > 4
            || parts
                .iter()
                .any(|part| part.len() > 3 || (!part.is_empty() && part.parse::<u8>().is_err()))
        {
            return 0;
        }
        self.0.insert_text(&filtered, char_index)
    }
    fn delete_char_range(&mut self, range: Range<CharIndex>) {
        self.0.delete_char_range(range);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn typing_paste_and_edit_preserve_ipv4_limits() {
        let mut value = String::new();
        let mut input = Input(&mut value);
        input.insert_text("a한203.0.113.42!", CharIndex(0));
        assert_eq!(input.as_str(), "203.0.113.42");
        assert_eq!(input.insert_text(".1", CharIndex(12)), 0);
        input.delete_char_range(CharIndex(10)..CharIndex(12));
        assert_eq!(input.insert_text("256", CharIndex(10)), 0);
        input.insert_text("25", CharIndex(10));
        assert_eq!(input.as_str(), "203.0.113.25");
        assert!(valid(input.as_str()));
    }
    #[test]
    fn only_complete_ipv4_addresses_can_be_added() {
        for value in ["", "192.168.", "192..0.1", "256.0.0.1", "01.2.3.4", "::1"] {
            assert!(!valid(value));
        }
        assert!(valid("203.0.113.42"));
        assert!(valid("0.0.0.0"));
    }
}
