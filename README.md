# RustyTube

## About

RustyTube is a small, self-contained video streaming application. Users can:
    1. Authenticate
    2. Upload videos
    3. Watch videos uploaded by themselves and other users

## Architecture

### Components
At a high level, RustyTube is composed of:
    * Rust backend microservices. For example, services for auth, uploading, viewing, handling video metadata, and video processing (e.g. transcoding, chunking).
    * A TypeScript React frontend.
    * Postgres databases for user data and video metadata.
    * Blob storage conforming to the S3 interface for storing video and manifest data.
    * An async message queue with at-least-once delivery semantics for the processing service to notify consumers about video processing status.

### Running locally
All of these components can be run locally via docker-compose.
