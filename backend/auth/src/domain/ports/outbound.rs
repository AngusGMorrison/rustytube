//! Driven ports: traits implemented by outbound adapters and consumed by
//! domain services.

use std::error::Error as StdError;
use std::future::Future;

use thiserror::Error;

use crate::domain::models::{EmailAddress, User};

/// Durable storage for [`User`] aggregates.
///
/// Consumed generically (not as `dyn UserRepository`) by domain services, so
/// `async fn` in this trait does not run into object-safety limitations.
/// Methods are desugared manually to `-> impl Future<..> + Send` rather than
/// written as `async fn`, so the returned future carries an explicit `Send`
/// bound: implementations run inside a multi-threaded Tokio runtime (e.g.
/// spawned tasks in the HTTP adapter), and a non-`Send` future should fail
/// to compile at the `impl` site, not with a confusing error deep inside
/// `tokio::spawn` at the call site.
pub trait UserRepository {
    /// Persists a new user.
    ///
    /// Must be an atomic "insert, and fail if the email is already taken"
    /// operation — implementations attempt the insert and map a
    /// unique-constraint violation on `email` to
    /// [`UserRepositoryError::EmailAlreadyExists`], rather than checking for
    /// existence first, which would race with concurrent inserts.
    fn create(&self, user: &User) -> impl Future<Output = Result<(), UserRepositoryError>> + Send;

    /// Looks up a user by email address.
    ///
    /// `Ok(None)` means "no user with this email" and is an expected,
    /// non-error outcome — used by login (to fetch the stored hash) and by
    /// callers translating a duplicate-email failure into a richer message.
    fn find_by_email(&self, email: &EmailAddress) -> impl Future<Output = Result<Option<User>, UserRepositoryError>> + Send;
}

#[derive(Debug, Error)]
pub enum UserRepositoryError {
    #[error("a user with this email address already exists")]
    EmailAlreadyExists,

    /// Catch-all for infrastructure failures (connection errors, timeouts,
    /// etc). Boxed to keep this domain-facing error type free of any
    /// concrete database crate's error type, while still preserving the
    /// underlying cause for logging.
    #[error("the user store is unavailable")]
    Unavailable(#[source] Box<dyn StdError + Send + Sync>),
}
