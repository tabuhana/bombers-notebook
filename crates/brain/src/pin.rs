//! The user's PIN, which is only ever kept as what Argon2id makes of it.

use argon2::password_hash::{Error, PasswordHasher, PasswordVerifier, phc::PasswordHash};
use argon2::{Algorithm, Argon2, Params, Version};
use shared::Secret;

/// In characters.
pub const LEAST: usize = 4;
/// So that each guess costs a fifth of a second and 64 MB, also away from Bombers.
const MEMORY: u32 = 64 * 1024;
const ROUNDS: u32 = 3;

const FAILED: &str = "The PIN couldn't be worked out on this PC. Try again";

/// With a salt of its own, so the same PIN never looks the same twice.
pub fn made(pin: &Secret) -> Result<String, String> {
    let slow = Params::new(MEMORY, ROUNDS, 1, None).map_err(|_| FAILED)?;
    let slow = Argon2::new(Algorithm::Argon2id, Version::default(), slow);
    let made: PasswordHash = slow
        .hash_password(pin.reveal().as_bytes())
        .map_err(|_| FAILED)?;
    Ok(made.to_string())
}

pub fn is(pin: &Secret, made: &str) -> Result<bool, String> {
    // How slow it is was written with it.
    match Argon2::default().verify_password(pin.reveal().as_bytes(), made) {
        Ok(()) => Ok(true),
        Err(Error::PasswordInvalid) => Ok(false),
        Err(_) => Err(FAILED.into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_same_pin_fits_and_it_cant_be_read_back() {
        let pin = Secret::new("73519");
        let (one, two) = (made(&pin).unwrap(), made(&pin).unwrap());
        assert!(one.starts_with("$argon2id$v=19$m=65536,t=3,p=1$"), "{one}");
        assert!(one != two && !one.contains("73519"));
        assert_eq!(is(&pin, &one), Ok(true));
        assert_eq!(is(&Secret::new("73518"), &one), Ok(false));
        assert!(is(&pin, "something else").is_err());
    }
}
