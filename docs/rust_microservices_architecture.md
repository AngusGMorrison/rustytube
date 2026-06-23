# Rust Microservices Architecture

## Crate Boundaries
A Rust service should be represented as a single crate.

## Hexagonal Architecture
Rust services follow the principles of hexagonal architecture. The business domain defines interfaces ("ports") to which concrete implementations ("adapters") of handlers, data stores, etc. must conform.

## Data ownership
A database can be owed by at most one service. Other services that access or change data must do so through the owning service's sync or async interfaces.

## Testing
Rust code should be at least 80% covered by unit tests.

All happy paths and significant error paths should be covered by integration tests.

## Observability
All backend services should emit structured traces to stdout using the tracing crate.

## Web Servers
The axum crate should be used wherever a web server is required.