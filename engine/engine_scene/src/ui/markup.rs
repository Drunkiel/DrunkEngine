//! Tags in texts, such as `<b>` and `<color=red>`.

/// How a letter differs from the settings of its text.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LetterStyle {
    pub bold: bool,
    pub italic: bool,
    /// sRGB with straight alpha.
    pub color: Option<[u8; 4]>,
    pub size: Option<LetterSize>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LetterSize {
    /// In units, like the font size.
    Units(f32),
    /// A multiple of the font size.
    Relative(f32),
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Tag {
    Bold,
    Italic,
    Color([u8; 4]),
    Size(LetterSize),
}

const COLORS: [(&str, u32); 20] = [
    ("aqua", 0x00ffff),
    ("black", 0x000000),
    ("blue", 0x0000ff),
    ("brown", 0xa52a2a),
    ("cyan", 0x00ffff),
    ("green", 0x008000),
    ("grey", 0x808080),
    ("gray", 0x808080),
    ("lime", 0x00ff00),
    ("magenta", 0xff00ff),
    ("maroon", 0x800000),
    ("navy", 0x000080),
    ("olive", 0x808000),
    ("orange", 0xffa500),
    ("purple", 0x800080),
    ("red", 0xff0000),
    ("silver", 0xc0c0c0),
    ("teal", 0x008080),
    ("white", 0xffffff),
    ("yellow", 0xffff00),
];

/// The letters that are shown, with their styles. Tags that are not known, and those that end
/// nothing, are shown like other text.
pub fn parse(text: &str) -> Vec<(char, LetterStyle)> {
    let mut result = Vec::with_capacity(text.len());
    let mut open: Vec<Tag> = Vec::new();
    let mut rest = text;
    let mut style = LetterStyle::default();
    while let Some(letter) = rest.chars().next() {
        if letter == '<'
            && let Some(end) = rest.find('>')
            && apply(&rest[1..end], &mut open)
        {
            style = style_of(&open);
            rest = &rest[end + 1..];
            continue;
        }
        result.push((letter, style));
        rest = &rest[letter.len_utf8()..];
    }
    result
}

/// Returns `false` if it is not a tag.
fn apply(tag: &str, open: &mut Vec<Tag>) -> bool {
    if let Some(name) = tag.strip_prefix('/') {
        let last = open.iter().rposition(|tag| match tag {
            Tag::Bold => name == "b",
            Tag::Italic => name == "i",
            Tag::Color(_) => name == "color",
            Tag::Size(_) => name == "size",
        });
        return last.map(|index| open.remove(index)).is_some();
    }
    let tag = match tag.split_once('=') {
        None if tag == "b" => Some(Tag::Bold),
        None if tag == "i" => Some(Tag::Italic),
        Some(("color", value)) => color(value.trim_matches('"')).map(Tag::Color),
        Some(("size", value)) => size(value.trim_matches('"')).map(Tag::Size),
        _ => None,
    };
    open.extend(tag);
    tag.is_some()
}

fn style_of(open: &[Tag]) -> LetterStyle {
    let mut style = LetterStyle::default();
    for tag in open {
        match tag {
            Tag::Bold => style.bold = true,
            Tag::Italic => style.italic = true,
            Tag::Color(color) => style.color = Some(*color),
            Tag::Size(size) => style.size = Some(*size),
        }
    }
    style
}

fn color(value: &str) -> Option<[u8; 4]> {
    let Some(digits) = value.strip_prefix('#') else {
        let (_, color) = COLORS
            .iter()
            .find(|(name, _)| value.eq_ignore_ascii_case(name))?;
        let [_, red, green, blue] = color.to_be_bytes();
        return Some([red, green, blue, 255]);
    };
    if !digits.bytes().all(|digit| digit.is_ascii_hexdigit()) {
        return None;
    }
    let number = u32::from_str_radix(digits, 16).ok()?;
    match digits.len() {
        3 => {
            let part = |shift: u32| ((number >> shift & 15) * 17) as u8;
            Some([part(8), part(4), part(0), 255])
        }
        6 => Some((number << 8 | 255).to_be_bytes()),
        8 => Some(number.to_be_bytes()),
        _ => None,
    }
}

fn size(value: &str) -> Option<LetterSize> {
    let (number, is_relative) = match value.strip_suffix('%') {
        Some(number) => (number, true),
        None => (value, false),
    };
    let number: f32 = number.parse().ok()?;
    if !(number > 0.0 && number <= 10_000.0) {
        return None;
    }
    Some(if is_relative {
        LetterSize::Relative(number / 100.0)
    } else {
        LetterSize::Units(number)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn letters(text: &str) -> String {
        parse(text).iter().map(|(letter, _)| letter).collect()
    }

    #[test]
    fn tags_change_letters() {
        let parsed = parse("a<b>b<color=#f80>c</b>d</color>e");
        let styles: Vec<_> = parsed.iter().map(|(_, s)| (s.bold, s.color)).collect();
        let orange = Some([255, 136, 0, 255]);
        assert_eq!(
            styles,
            [
                (false, None),
                (true, None),
                (true, orange),
                (false, orange),
                (false, None)
            ]
        );
        let size = |text: &str| parse(text)[0].1.size;
        assert_eq!(size("<size=30>x"), Some(LetterSize::Units(30.0)));
        assert_eq!(size("<size=150%>x"), Some(LetterSize::Relative(1.5)));
    }

    #[test]
    fn other_text_stays() {
        for text in [
            "1 < 2 > 1",
            "<x>",
            "</b>",
            "<color=nothing>",
            "<size=-1>",
            "<",
        ] {
            assert_eq!(letters(text), text);
        }
        assert_eq!(letters("ż<i>ó</i>ł"), "żół");
    }
}
