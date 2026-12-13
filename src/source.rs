/// A source range with absolute character offsets and its starting location.
/// `end` is exclusive. Offsets count characters, not UTF-8 bytes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Span {
    pub start: usize,
    pub end: usize,
    pub line: usize,
    pub column: usize,
}

impl Span {
    /// Cover two already-located components, keeping the first one's location.
    pub fn through(self, last: Self) -> Self {
        Self {
            end: last.end,
            ..self
        }
    }
}
