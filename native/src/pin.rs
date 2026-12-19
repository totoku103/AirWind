use eframe::egui::{TextBuffer, text::CharIndex};
use std::ops::Range;

pub struct Input<'a>(pub &'a mut String);

impl TextBuffer for Input<'_> {
    fn type_id(&self) -> std::any::TypeId {
        std::any::TypeId::of::<Input<'static>>()
    }
    fn is_mutable(&self) -> bool {
        true
    }
    fn as_str(&self) -> &str {
        self.0.as_str()
    }
    fn insert_text(&mut self, text: &str, char_index: CharIndex) -> usize {
        let remaining = 4usize.saturating_sub(self.0.len());
        let digits: String = text
            .chars()
            .filter(char::is_ascii_digit)
            .take(remaining)
            .collect();
        self.0.insert_text(&digits, char_index)
    }
    fn delete_char_range(&mut self, range: Range<CharIndex>) {
        self.0.delete_char_range(range);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn typing_and_paste_accept_only_four_ascii_digits() {
        let mut value = String::new();
        let mut input = Input(&mut value);
        assert_eq!(input.insert_text("a한!０12 34x5", CharIndex(0)), 4);
        assert_eq!(input.as_str(), "1234");
        assert_eq!(input.insert_text("9", CharIndex(4)), 0);
        input.delete_char_range(CharIndex(1)..CharIndex(3));
        assert_eq!(input.insert_text("a09", CharIndex(1)), 2);
        assert_eq!(input.as_str(), "1094");
        input.replace_with("00-12");
        assert_eq!(input.as_str(), "0012");
    }
}
