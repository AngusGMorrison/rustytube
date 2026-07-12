# Project Structure

## Overview

RustyTube is organised as a monorepo containing five Rust microservices, three shared
internal crates, a TypeScript/React frontend, and infrastructure configuration.

```
rustytube/
├── Cargo.toml                   # Workspace root
├── .gitignore
│
├── backend/                    # Rust microservices
│   ├── auth/
│   ├── upload/
│   ├── watch/
│   ├── video_metadata/
│   └── processing/
│
├── crates/                      # Shared internal Rust crates
│   ├── auth-token/
│   ├── common/
│   └── testkit/
│
├── frontend/                    # TypeScript/React application
│
└── infra/                       # Non-code infrastructure config
    ├── docker/
    └── config/
```

## Backend

Each service is a single Cargo crate (see [rust_microservices_architecture.md](rust_microservices_architecture.md)).
The internal layout follows hexagonal architecture in every service:

```
backend/<name>/
├── Cargo.toml
├── migrations/                  # present only where the service owns a database
└── src/
    ├── lib.rs                   # declares pub mod adapters; pub mod domain;
    ├── main.rs                  # thin entrypoint, delegates to lib
    ├── domain.rs                # declares pub mod models; pub mod ports;
    ├── domain/
    │   ├── models.rs            # entities and value objects
    │   ├── ports.rs             # declares pub mod inbound; pub mod outbound;
    │   └── ports/
    │       ├── inbound.rs       # driving ports (use-case traits)
    │       └── outbound.rs      # driven ports (repository / client traits)
    ├── adapters.rs              # declares pub mod inbound; pub mod outbound;
    └── adapters/
        ├── inbound.rs           # concrete implementations of driving ports
        └── outbound.rs          # concrete implementations of driven ports
```

### auth

Handles registration, login, and token issuance. Owns the **users** database.

```
adapters/
  inbound/
    http/          # REST endpoints: register, login, refresh
  outbound/
    postgres/      # user repository
migrations/        # users DB schema
```

### upload

Accepts video uploads from the frontend, stores raw video in blob storage.

```
adapters/
  inbound/
    http/          # multipart upload endpoint
  outbound/
    s3/            # raw video storage
```

### watch

Serves HLS manifests and video segments to the frontend.

```
adapters/
  inbound/
    http/          # manifest and segment endpoints
  outbound/
    s3/            # manifest and segment retrieval
```

### video_metadata

Owns the **video metadata** database. Exposes a REST API for querying and
updating video records, and subscribes to processing-status events from the
message queue to update video state when processing completes.

```
adapters/
  inbound/
    http/          # CRUD endpoints for video metadata
    queue/         # processing-status event consumer
  outbound/
    postgres/      # video metadata repository
migrations/        # video metadata DB schema
```

### processing

Transcodes uploaded videos and chunks them into HLS segments, then publishes
processing-status events to the message queue. The inbound trigger mechanism
(HTTP callback, upstream queue, S3 event, etc.) is not yet decided and is left
unimplemented at this stage.

```
adapters/
  inbound/         # trigger mechanism TBD
  outbound/
    s3/            # read raw video; write HLS segments and manifests
    ffmpeg/        # transcoding adapter
    queue/         # processing-status event producer
```

## Shared Crates

| Crate | Purpose |
|---|---|
| `common` | Cross-cutting types: shared error kinds, ID newtypes, tracing setup |
| `auth-token` | JWT creation and validation logic; consumed by `upload`, `watch`, and `video_metadata` to authenticate requests without calling `auth` on every request |
| `testkit` | Test helpers shared across services: DB fixture builders, test-database setup, mock adapters. Added as a `[dev-dependency]` only. |

## Frontend

Initialized with Vite + React + TypeScript.

```
frontend/
├── package.json
├── tsconfig.json
├── vite.config.ts
└── src/
    ├── api/           # typed clients, one file per service
    ├── components/
    │   ├── auth/
    │   ├── video/
    │   └── shared/
    ├── hooks/
    ├── pages/
    └── types/
```

## Infrastructure

`infra/` holds configuration files that are not service code and do not belong
inside any single service directory.

```
infra/
├── docker/            # one Dockerfile per service (built from repo root)
└── config/            # shared runtime config (e.g. nginx reverse proxy)
```

## Data Ownership

| Database | Owner | Schema location |
|---|---|---|
| users | `auth` | `backend/auth/migrations/` |
| video metadata | `video_metadata` | `backend/video_metadata/migrations/` |

Other services access data only through the owning service's API, per the
policy in [rust_microservices_architecture.md](rust_microservices_architecture.md).
