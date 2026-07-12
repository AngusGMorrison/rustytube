//! Driving ports: use-case traits implemented by domain services and
//! consumed by inbound adapters.

use std::error::Error as StdError;
use std::future::Future;

use thiserror::Error;

use crate::domain::models::{AuthenticatedUser, EmailAddress, Password, User};

/// Use cases for creating and authenticating [`User`]s.
///
/// Methods are desugared manually to `-> impl Future<..> + Send` rather than
/// written as `async fn`, so the returned future carries an explicit `Send`
/// bound: implementations run inside a multi-threaded Tokio runtime (e.g.
/// spawned tasks in the HTTP adapter), and a non-`Send` future should fail
/// to compile at the `impl` site, not with a confusing error deep inside
/// `tokio::spawn` at the call site.
pub trait AuthService {
    /// Registers a new user with the given email and password.
    ///
    /// `email` and `password` are already-validated value objects — all
    /// syntactic/format validation happens earlier, in
    /// `EmailAddress::parse` / `Password::new` — so this error type carries
    /// no validation variants.
    fn create_user(&self, email: EmailAddress, password: Password) -> impl Future<Output = Result<User, CreateUserError>> + Send;

    /// Verifies credentials and returns the authenticated user together
    /// with the token issued for the session.
    fn login(&self, email: EmailAddress, password: Password) -> impl Future<Output = Result<AuthenticatedUser, LoginError>> + Send;
}

#[derive(Debug, Error)]
pub enum CreateUserError {
    #[error("a user with this email address already exists")]
    EmailAlreadyExists,

    #[error("the user store is unavailable")]
    Unavailable(#[source] Box<dyn StdError + Send + Sync>),
}

#[derive(Debug, Error)]
pub enum LoginError {
    /// Deliberately conflates "no such user" and "wrong password" into a
    /// single variant to prevent user enumeration via error responses. The
    /// future service implementation should also guard against a timing
    /// side-channel between the two cases, e.g. by performing a dummy hash
    /// comparison when the email isn't found.
    #[error("invalid email address or password")]
    InvalidCredentials,

    #[error("the user store is unavailable")]
    Unavailable(#[source] Box<dyn StdError + Send + Sync>),
}
