//! Text that came from the network.

/// Longest name kept.
pub const MAX_NAME: usize = 255;

/// Makes a name safe to store and show: no control characters or direction marks, limited length.
/// Nothing is left of a name that holds only such characters.
pub fn clean(raw: &str) -> Option<String> {
    let hidden = |c: char| {
        c.is_control()
            || matches!(c, '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}')
            || matches!(c, '\u{2066}'..='\u{2069}' | '\u{FEFF}')
    };
    let text: String = raw.chars().filter(|c| !hidden(*c)).take(MAX_NAME).collect();
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_string())
}
