pub const INTERNAL_DEFAULT_MS: i32 = 0;
pub const DEFAULT_MS: i32 = 0;
pub const MIN_MS: i32 = -1500;
pub const MAX_MS: i32 = 1500;

pub fn to_internal(display: i32) -> i32 {
    display + INTERNAL_DEFAULT_MS
}
pub fn to_display(internal: i32) -> i32 {
    internal - INTERNAL_DEFAULT_MS
}

pub fn parse(value: &str) -> Result<i32, &'static str> {
    let value = value
        .trim()
        .parse::<i32>()
        .map_err(|_| crate::tr!("정수로 입력하세요."))?;
    if !(MIN_MS..=MAX_MS).contains(&value) {
        return Err(crate::tr!("보정 범위는 −1500~1500ms입니다."));
    }
    Ok(value)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn display_zero_has_no_hidden_delay() {
        assert_eq!(parse("0"), Ok(DEFAULT_MS));
        assert_eq!(to_internal(DEFAULT_MS), 0);
        assert_eq!(to_internal(100), 100);
        assert_eq!(to_internal(-100), -100);
        assert_eq!(to_display(600), 600);
        assert_eq!(parse("-1500"), Ok(MIN_MS));
        assert_eq!(parse("1500"), Ok(MAX_MS));
        assert_eq!(to_internal(MIN_MS), -1500);
        assert_eq!(to_internal(MAX_MS), 1500);
        for invalid in ["", "1.5", "NaN", "1501", "-1501", "2147483648"] {
            assert!(parse(invalid).is_err());
        }
    }
}
