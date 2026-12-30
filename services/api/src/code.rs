use rand::RngExt;

/// Without I, L, O and U, which are easy to misread.
const ALPHABET: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
const GROUP: usize = 4;

pub fn generate() -> String {
    let mut random = rand::rng();
    let mut group = || -> String {
        (0..GROUP)
            .map(|_| char::from(ALPHABET[random.random_range(0..ALPHABET.len())]))
            .collect()
    };
    format!("{}-{}", group(), group())
}

/// Turns what a person typed into the stored form.
pub fn normalize(typed: &str) -> Option<String> {
    let mut code = String::new();
    for letter in typed.chars().filter(|c| !c.is_whitespace() && *c != '-') {
        let letter = match letter.to_ascii_uppercase() {
            'O' => '0',
            'I' | 'L' => '1',
            other => other,
        };
        if !letter.is_ascii() || !ALPHABET.contains(&(letter as u8)) || code.len() > 2 * GROUP {
            return None;
        }
        if code.len() == GROUP {
            code.push('-');
        }
        code.push(letter);
    }
    (code.len() == 2 * GROUP + 1).then_some(code)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generated_codes_are_already_normalized() {
        for _ in 0..1000 {
            let code = generate();
            assert_eq!(normalize(&code), Some(code));
        }
    }

    #[test]
    fn accepts_what_people_type() {
        for typed in ["K7M2-QP91", "k7m2qp9l", " k7m2 qp9i ", "K7-M2-QP-91"] {
            assert_eq!(normalize(typed).as_deref(), Some("K7M2-QP91"), "{typed}");
        }
        assert_eq!(normalize("oooo-0000").as_deref(), Some("0000-0000"));
    }

    #[test]
    fn refuses_what_is_not_a_code() {
        for typed in [
            "",
            "K7M2",
            "K7M2-QP9",
            "K7M2-QP9XX",
            "K7M2-QP9U",
            "K7M2-QP9é",
            "K7M2_QP9X",
        ] {
            assert_eq!(normalize(typed), None, "{typed}");
        }
    }
}
