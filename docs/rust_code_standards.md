* All Rust code must conform to Clippy lints except where explicitly suppressed.
* Do not use mod.rs. This is an outdated standard.
* Use Rust edition 2024.

## Unit test structure

Unit tests live in a `#[cfg(test)]` module at the bottom of the file under test.
The top-level test module is named after the type or concept being tested (e.g.
`config_builder_tests`). Individual test functions use plain-English names that
describe the expected behaviour.

Nested modules (e.g. `port_tests`, `read_timeout_tests`) are added only when
there is genuine ambiguity to resolve — for example, when a type has multiple
fields or methods and grouping tests by field or method prevents name collisions
and aids navigation. Do not add nested modules when testing a single function or
concept with a flat set of behaviours; place the tests directly in the top-level
module instead.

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
