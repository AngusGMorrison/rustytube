* All Rust code must conform to Clippy lints except where explicitly suppressed.
* Do not use mod.rs. This is an outdated standard.
* Use Rust edition 2024.

## Unit test structure

Unit tests live in a `#[cfg(test)]` module at the bottom of the file under test.
The top-level test module is named after the type or concept being tested (e.g.
`config_builder_tests`). Individual test functions use plain-English names that
describe the expected behaviour.

Nested modules are added per method (or trait impl) under test — e.g.
`port_tests` and `read_timeout_tests` for `Config::port` and
`Config::read_timeout`, or `eq_tests` for a manual `PartialEq` impl —
whenever a type has **more than one** method being tested. This is not
solely about avoiding literal name collisions between test functions: even
when test names happen not to collide, a flat list of tests spanning several
methods is ambiguous about which method each test exercises. Nesting by
method removes that ambiguity by making it visible in the module path (e.g.
`password_tests::new_tests::returns_error_when_input_is_shorter_than_min_length`
unambiguously tests `Password::new`, not some other method). Name each
nested module `<method_name>_tests`.

Only skip nesting when a type has exactly one method under test — a single
flat module for that one method's behaviours is fine, since there is no
second method to disambiguate from. Do not keep tests for multiple methods
flat in one module just because their individual names don't collide; the
problem nesting solves is "which method is this testing?", not merely "do
these two names clash?"

Each nested module re-exports its parent's scope with `use super::*` so that
private fields and types are accessible without redundant import paths.

When a test name describes behaviour that only applies under a specific condition,
use `_when_` to separate the outcome from the condition (e.g.
`uses_the_default_when_no_value_supplied`, `returns_error_when_input_is_empty`).

Default values are extracted to public associated constants on the type that owns
them (e.g. `ConfigBuilder::DEFAULT_PORT`) and both the implementation and the
tests reference these constants — never hardcoded literals. This way, changing a
default is a one-line edit and tests stay correct automatically.

```rust
pub struct Config {
    port: u16,
    read_timeout: Duration,
    write_timeout: Duration,
}

impl Config {
    pub fn builder() -> ConfigBuilder {
        ConfigBuilder::default()
    }
}

pub struct ConfigBuilder {
    port: u16,
    read_timeout: Duration,
    write_timeout: Duration,
}

impl Default for ConfigBuilder {
    fn default() -> Self {
        Self {
            port: Self::DEFAULT_PORT,
            read_timeout: Self::DEFAULT_READ_TIMEOUT,
            write_timeout: Self::DEFAULT_WRITE_TIMEOUT,
        }
    }
}

impl ConfigBuilder {
    pub const DEFAULT_PORT: u16 = 8080;
    pub const DEFAULT_READ_TIMEOUT: Duration = Duration::from_secs(30);
    pub const DEFAULT_WRITE_TIMEOUT: Duration = Duration::from_secs(30);

    pub fn port(mut self, port: u16) -> Self {
        self.port = port;
        self
    }

    pub fn read_timeout(mut self, timeout: Duration) -> Self {
        self.read_timeout = timeout;
        self
    }

    pub fn write_timeout(mut self, timeout: Duration) -> Self {
        self.write_timeout = timeout;
        self
    }

    pub fn build(self) -> Config {
        Config {
            port: self.port,
            read_timeout: self.read_timeout,
            write_timeout: self.write_timeout,
        }
    }
}

#[cfg(test)]
mod config_builder_tests {
    use super::*;

    mod port_tests {
        use super::*;

        #[test]
        fn uses_the_default_when_no_value_supplied() {
            let config = Config::builder().build();
            assert_eq!(config.port, ConfigBuilder::DEFAULT_PORT);
        }

        #[test]
        fn sets_the_port() {
            let config = Config::builder().port(9090).build();
            assert_eq!(config.port, 9090);
        }
    }

    mod read_timeout_tests {
        use super::*;

        #[test]
        fn uses_the_default_when_no_value_supplied() {
            let config = Config::builder().build();
            assert_eq!(config.read_timeout, ConfigBuilder::DEFAULT_READ_TIMEOUT);
        }

        #[test]
        fn sets_the_read_timeout() {
            let timeout = Duration::from_secs(10);
            let config = Config::builder().read_timeout(timeout).build();
            assert_eq!(config.read_timeout, timeout);
        }
    }

    mod write_timeout_tests {
        use super::*;

        #[test]
        fn uses_the_default_when_no_value_supplied() {
            let config = Config::builder().build();
            assert_eq!(config.write_timeout, ConfigBuilder::DEFAULT_WRITE_TIMEOUT);
        }

        #[test]
        fn sets_the_write_timeout() {
            let timeout = Duration::from_secs(10);
            let config = Config::builder().write_timeout(timeout).build();
            assert_eq!(config.write_timeout, timeout);
        }
    }
}
```

## Error handling

Use `thiserror` for domain and port-boundary errors: every fallible
operation exposed by a port or a domain value object returns a structured,
named error type that callers can match on, never an opaque error.

Choose the error type's shape by how many ways the operation can fail:

* **One failure mode** — a struct, not a one-variant enum (e.g.
  `EmailAddressError(String)`).
* **More than one failure mode** — an enum, one variant per failure mode
  (e.g. `PasswordError::TooShort` / `PasswordError::TooLong`).

A catch-all variant for infrastructure failures a caller can't meaningfully
react to (a connection error, a timeout) may still wrap a boxed source error
for logging — e.g. `Unavailable(#[source] Box<dyn std::error::Error + Send +
Sync>)`. This is different from returning `Box<dyn Error>` as an entire
port's error type, which we avoid: the point is that callers can always
match on the *specific* variants they care about, with the box confined to
a single named fallback case.

Don't add blanket `From` conversions between a driven port's error type and
a driving port's error type (e.g. no `impl From<UserRepositoryError> for
LoginError`). A repository-level variant like `EmailAlreadyExists` may have
no sensible meaning in a different use case (it means nothing coming out of
a `login` call) — translate explicitly with a `match` in the service
implementation instead.

## Domain and port design

* **Parse, don't validate.** Value objects are constructed only through a
  fallible `parse`/`new` function (e.g. `EmailAddress::parse`,
  `Password::new`). Ports and services take the validated value object, not
  a raw primitive, so their own error types never need validation variants.
* **No check-then-insert.** A port method that must enforce uniqueness
  (e.g. `UserRepository::create`) attempts the write and maps a constraint
  violation to a specific error variant, rather than checking existence
  first — check-then-insert races against concurrent callers.
* **`Option`, not an error variant, for "not found."** A lookup method
  returns `Result<Option<T>, Error>`; a missing record is an expected
  outcome, not a failure.
* **Entity equality is identity equality.** Entities implement `PartialEq`
  by hand, comparing the ID field only — not derived structural equality
  across every field.
* **Constructors that bypass a normal invariant are `pub(crate)`, with a
  doc comment naming who may call them and why** (e.g. a `from_parts`
  constructor used only by an adapter to hydrate a row loaded from storage,
  restricted so nothing outside the crate can fabricate an entity with an
  arbitrary pre-existing ID).
* **Don't name a swappable backend in a port's doc comment.** Describe the
  contract ("durable storage for `User` aggregates"), not today's chosen
  implementation ("a SQLite-backed store") — that comment goes stale the
  moment the concrete adapter changes, and the whole point of the port is
  that callers shouldn't need to know.
* **Credential-checking operations don't distinguish "not found" from
  "wrong credential."** A login-style failure collapses every distinct
  internal cause into one variant (e.g. `InvalidCredentials`), so a
  caller — and anything downstream of it, like an HTTP response — can't be
  used to enumerate valid identities. Watch for timing side-channels
  between the internal code paths that produced the single external
  variant.
* **Naming**: `*Service` for a domain service (a driving port's
  implementation, or the driving port trait itself), `*Repository` for a
  port representing a store of data.

## Secrets

Wrap any in-memory secret (passwords, password hashes, API keys, etc.) in
`secrecy::SecretString` (or another `secrecy` type), not a hand-rolled
`Debug` redaction. This gives redacted `Debug` output and zeroize-on-drop
for free, and composes with anything else built against `secrecy`.

Constructors for types that wrap a secret take the `secrecy` type directly
— `fn new(input: SecretString)` — not `impl Into<SecretString>` and not a
raw `&str`/`String`. This forces the conversion from a raw value to happen
at the call site, as early as possible, so there's never a window where an
unwrapped, non-zeroizing copy of the secret could be passed around or
accidentally logged.

## Async trait methods

Desugar `async fn` manually to `fn ... -> impl Future<Output = T> + Send`
in trait definitions, rather than writing `async fn` directly (which would
need `#[allow(async_fn_in_trait)]` to silence the lint warning that its
returned future carries no `Send` bound). Pinning the `Send` bound
explicitly at the trait definition means a non-`Send` implementation fails
to compile at the `impl` site, not with a confusing error wherever it's
later spawned onto the Tokio runtime.

## Dependency management

All external dependencies are declared once in the workspace root's
`[workspace.dependencies]`, including path dependencies on this workspace's
own shared crates. Member crates reference them with `{ workspace = true }`
rather than repeating a version/feature spec — this is the only way to keep
version and feature selection from drifting between crates now that there's
more than one.

Disable default features on a dependency that would otherwise pull in
something unwanted and unused (e.g. `serde` support pulled in by an
otherwise-unrelated crate) — don't let a transitive default silently
violate a rule like "the domain layer doesn't derive `Serialize`."

## Building interfaces ahead of their implementation

When a piece of design is deliberately deferred (e.g. a token type pending
a future JWT design), represent it with a `pub type Alias = StandIn` and a
doc comment naming what will replace it and why — not left untyped, and not
blocking on designing the real thing.

Code that's unused only because its caller doesn't exist yet (e.g. a
`pub(crate)` constructor an adapter will call in a later phase) should get
a real test that exercises it, giving it genuine coverage instead of a
silent `#[allow(dead_code)]`. If a lint still fires because it's checking a
target where the test code isn't compiled (e.g. `cargo clippy --all-targets`
checking the plain lib target separately from the test target), scope the
suppression precisely — `#[cfg_attr(not(test), allow(dead_code))]` — and
say in a comment what will consume it and when.
