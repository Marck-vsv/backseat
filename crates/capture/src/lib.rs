//! Screen and sound of this PC, without Discord and without echo. Windows only.
//! What was measured to get here is in the README.
#![cfg(windows)]

pub mod screen;
pub mod sound;

#[cfg(test)]
mod on_purpose {
    #[test]
    fn fails_on_purpose() {
        panic!("on purpose");
    }
}
