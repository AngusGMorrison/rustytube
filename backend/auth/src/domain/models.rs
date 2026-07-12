//! Domain entities and value objects for the auth service.

use std::fmt;

use secrecy::{ExposeSecret, SecretString};
use thiserror::Error;
use uuid::Uuid;

// ---------------------------------------------------------------------
// UserId
// ---------------------------------------------------------------------

/// Uniquely identifies a [`User`].
///
/// Generated in the domain, not by the database, so identity remains
/// portable across storage backends.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct UserId(Uuid);

impl UserId {
    /// Generates a new, random `UserId`.
    #[allow(clippy::new_without_default)]
    pub fn new() -> Self {
        Self(Uuid::new_v4())
    }

    pub fn as_uuid(&self) -> Uuid {
        self.0
    }
}

impl From<Uuid> for UserId {
    fn from(id: Uuid) -> Self {
        Self(id)
    }
}

impl fmt::Display for UserId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(&self.0, f)
    }
}

// ---------------------------------------------------------------------
// EmailAddress
// ---------------------------------------------------------------------

/// A validated, normalized email address; uniquely identifies a [`User`].
///
/// Constructed via [`EmailAddress::parse`] — the single point at which raw,
/// untrusted input becomes a trusted domain value ("parse, don't validate").
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct EmailAddress(String);

impl EmailAddress {
    /// Parses and normalizes a raw email address string.
    ///
    /// Normalization lower-cases the address using ASCII-only case folding
    /// (not `str::to_lowercase`, which is Unicode-locale-dependent, e.g. for
    /// Turkish dotted/dotless I) so lookups and uniqueness checks are
    /// predictable and portable.
    pub fn parse(input: &str) -> Result<Self, EmailAddressError> {
        let trimmed = input.trim();
        let parsed: email_address::EmailAddress = trimmed
            .parse()
            .map_err(|_| EmailAddressError(trimmed.to_owned()))?;
        Ok(Self(parsed.as_str().to_ascii_lowercase()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for EmailAddress {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(&self.0, f)
    }
}

#[derive(Debug, Error, Clone, PartialEq, Eq)]
#[error("'{0}' is not a structurally valid email address")]
pub struct EmailAddressError(String);

// ---------------------------------------------------------------------
// Password
// ---------------------------------------------------------------------

/// A validated plaintext password, held only transiently in memory before
/// being hashed (registration) or checked against a stored hash (login).
///
/// Wraps a [`SecretString`], so `Debug` output is redacted and the memory
/// is zeroized on drop — this type can never accidentally leak into logs,
/// panics, or error messages.
#[derive(Debug)]
pub struct Password(SecretString);

impl Password {
    pub const MIN_LENGTH: usize = 8;
    pub const MAX_LENGTH: usize = 256;

    /// Validates a password against length constraints.
    ///
    /// Takes an already-wrapped [`SecretString`] rather than a raw `&str`
    /// or `String`, so callers must convert at the point the plaintext
    /// value is first produced instead of implicitly inside this
    /// constructor — the earliest possible conversion, with no window
    /// where an unwrapped, non-zeroizing copy could be passed around or
    /// accidentally logged.
    ///
    /// Length is measured in `char`s, not bytes, so multi-byte UTF-8
    /// passwords aren't penalized relative to ASCII ones.
    pub fn new(input: SecretString) -> Result<Self, PasswordError> {
        let len = input.expose_secret().chars().count();
        if len < Self::MIN_LENGTH {
            return Err(PasswordError::TooShort {
                min: Self::MIN_LENGTH,
            });
        }
        if len > Self::MAX_LENGTH {
            return Err(PasswordError::TooLong {
                max: Self::MAX_LENGTH,
            });
        }
        Ok(Self(input))
    }
}

impl ExposeSecret<str> for Password {
    fn expose_secret(&self) -> &str {
        self.0.expose_secret()
    }
}

#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum PasswordError {
    #[error("password must be at least {min} characters long")]
    TooShort { min: usize },
    #[error("password must be at most {max} characters long")]
    TooLong { max: usize },
}

// ---------------------------------------------------------------------
// PasswordHash
// ---------------------------------------------------------------------

/// An opaque, already-hashed password, stored in a self-describing encoded
/// format that embeds the salt and any parameters alongside the hash itself
/// — there is no separate `salt` field anywhere in this domain layer.
///
/// This type performs no hashing itself; the future `AuthService`
/// implementation is responsible for producing one. Wraps a [`SecretString`]
/// for the same redaction/zeroize guarantees as [`Password`].
#[derive(Debug)]
pub struct PasswordHash(SecretString);

impl PasswordHash {
    /// Wraps an already-encoded hash. Takes a [`SecretString`] directly, for
    /// the same reason as [`Password::new`]: callers convert at the point
    /// the raw value is produced, not implicitly inside this constructor.
    pub fn new(encoded: SecretString) -> Self {
        Self(encoded)
    }
}

impl ExposeSecret<str> for PasswordHash {
    fn expose_secret(&self) -> &str {
        self.0.expose_secret()
    }
}

// ---------------------------------------------------------------------
// User
// ---------------------------------------------------------------------

#[derive(Debug)]
pub struct User {
    id: UserId,
    email: EmailAddress,
    password_hash: PasswordHash,
}

impl User {
    /// Creates a brand-new user, generating a fresh [`UserId`].
    pub fn new(email: EmailAddress, password_hash: PasswordHash) -> Self {
        Self {
            id: UserId::new(),
            email,
            password_hash,
        }
    }

    /// Reconstructs a user from parts already known to be valid — e.g. when
    /// a `UserRepository` adapter hydrates a row loaded from storage.
    /// Unlike [`User::new`], this does not generate a new ID. Restricted to
    /// the crate so only trusted adapter code can fabricate a `User` with a
    /// pre-existing ID.
    ///
    /// Unused outside tests until the outbound adapter (next phase) calls
    /// it to hydrate rows loaded from storage.
    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) fn from_parts(id: UserId, email: EmailAddress, password_hash: PasswordHash) -> Self {
        Self {
            id,
            email,
            password_hash,
        }
    }

    pub fn id(&self) -> UserId {
        self.id
    }

    pub fn email(&self) -> &EmailAddress {
        &self.email
    }

    pub fn password_hash(&self) -> &PasswordHash {
        &self.password_hash
    }
}

/// Entity equality is identity equality: two `User`s are equal iff their
/// IDs match, regardless of what their other fields hold.
impl PartialEq for User {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}

impl Eq for User {}

// ---------------------------------------------------------------------
// AuthenticatedUser
// ---------------------------------------------------------------------

/// Placeholder for a signed authentication token.
///
/// Will be replaced by a dedicated type from `crates/auth-token` once JWT
/// issuance and validation are designed as their own piece of work.
pub type Token = String;

/// A user who has successfully authenticated, paired with the token issued
/// for that session.
#[derive(Debug, PartialEq, Eq)]
pub struct AuthenticatedUser {
    user: User,
    token: Token,
}

impl AuthenticatedUser {
    pub fn new(user: User, token: Token) -> Self {
        Self { user, token }
    }

    pub fn user(&self) -> &User {
        &self.user
    }

    pub fn token(&self) -> &Token {
        &self.token
    }
}

#[cfg(test)]
mod user_tests {
    use super::*;

    fn password_hash() -> PasswordHash {
        PasswordHash::new(SecretString::from("hash"))
    }

    mod new_tests {
        use super::*;

        #[test]
        fn generates_a_unique_id_each_time() {
            let email = EmailAddress::parse("user@example.com").unwrap();
            let user_a = User::new(email.clone(), password_hash());
            let user_b = User::new(email, password_hash());
            assert_ne!(user_a.id(), user_b.id());
        }
    }

    mod from_parts_tests {
        use super::*;

        #[test]
        fn preserves_the_given_id() {
            let id = UserId::new();
            let email = EmailAddress::parse("user@example.com").unwrap();
            let user = User::from_parts(id, email, password_hash());
            assert_eq!(user.id(), id);
        }
    }

    mod eq_tests {
        use super::*;

        #[test]
        fn is_based_on_id_alone() {
            let id = UserId::new();
            let email_a = EmailAddress::parse("a@example.com").unwrap();
            let email_b = EmailAddress::parse("b@example.com").unwrap();
            let user_a = User::from_parts(id, email_a, password_hash());
            let user_b = User::from_parts(id, email_b, password_hash());
            assert_eq!(user_a, user_b);
        }
    }
}

#[cfg(test)]
mod email_address_tests {
    use super::*;

    #[test]
    fn succeeds_when_input_is_a_valid_email() {
        let email = EmailAddress::parse("user@example.com").unwrap();
        assert_eq!(email.as_str(), "user@example.com");
    }

    #[test]
    fn lowercases_the_address_when_input_has_mixed_case() {
        let email = EmailAddress::parse("User@Example.COM").unwrap();
        assert_eq!(email.as_str(), "user@example.com");
    }

    #[test]
    fn trims_surrounding_whitespace() {
        let email = EmailAddress::parse("  user@example.com  ").unwrap();
        assert_eq!(email.as_str(), "user@example.com");
    }

    #[test]
    fn returns_error_when_input_is_not_structurally_valid() {
        assert!(EmailAddress::parse("not-an-email").is_err());
    }
}

#[cfg(test)]
mod password_tests {
    use super::*;

    mod new_tests {
        use super::*;

        #[test]
        fn succeeds_when_input_meets_length_bounds() {
            let input = "a".repeat(Password::MIN_LENGTH);
            assert!(Password::new(SecretString::from(input)).is_ok());
        }

        #[test]
        fn returns_error_when_input_is_shorter_than_min_length() {
            let input = "a".repeat(Password::MIN_LENGTH - 1);
            let result = Password::new(SecretString::from(input));
            assert_eq!(
                result.unwrap_err(),
                PasswordError::TooShort {
                    min: Password::MIN_LENGTH
                }
            );
        }

        #[test]
        fn returns_error_when_input_is_longer_than_max_length() {
            let input = "a".repeat(Password::MAX_LENGTH + 1);
            let result = Password::new(SecretString::from(input));
            assert_eq!(
                result.unwrap_err(),
                PasswordError::TooLong {
                    max: Password::MAX_LENGTH
                }
            );
        }
    }

    mod expose_secret_tests {
        use super::*;

        #[test]
        fn returns_the_original_value() {
            let password = Password::new(SecretString::from("super-secret-password")).unwrap();
            assert_eq!(password.expose_secret(), "super-secret-password");
        }
    }

    mod debug_tests {
        use super::*;

        #[test]
        fn never_contains_the_plaintext_value() {
            let password = Password::new(SecretString::from("super-secret-password")).unwrap();
            assert!(!format!("{password:?}").contains("super-secret-password"));
        }
    }
}
