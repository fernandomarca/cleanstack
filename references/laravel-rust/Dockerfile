# syntax=docker/dockerfile:1
#
# One image runs every process of the application; choose one with the command:
#   (none)            the web server, on port 8000
#   queue:work        a queue worker (outbox relay, consumers, emails, broadcasts)
#   schedule:work     the scheduler (outbox:relay every minute, outbox:prune daily)
#   migrate --force   the migrations, once per deploy before the new version serves
# Configure it with environment variables (see .env.example); the image holds no secrets.
# WebSockets are not one of these processes: point REVERB_* at a service that speaks the Pusher
# protocol (`reverb:start` is a development server).

# cleanstack:web:start
FROM node:24-bookworm-slim AS assets
WORKDIR /app
COPY package.json package-lock.json ./
RUN npm ci
COPY vite.config.ts tsconfig.json ./
COPY resources resources
COPY public public
# Vite bakes these into the browser bundle, so they are build arguments...
ARG VITE_REVERB_APP_KEY=""
ARG VITE_REVERB_HOST=""
ARG VITE_REVERB_PORT="443"
ARG VITE_REVERB_SCHEME="https"
RUN npm run build

# cleanstack:web:end
FROM rust:1-bookworm AS binary
WORKDIR /app
COPY . .
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/app/target \
    cargo build --release --locked \
    && cp target/release/laravel-rust-clean /usr/local/bin/app

FROM debian:bookworm-slim
RUN apt-get update \
    && apt-get install --yes --no-install-recommends ca-certificates \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --system --home-dir /app app
WORKDIR /app
COPY --from=binary /usr/local/bin/app ./app
# cleanstack:web:start
COPY --from=assets /app/public public
COPY resources/views resources/views
# cleanstack:web:end
RUN mkdir -p storage/app storage/logs && chown -R app:app storage
USER app
ENV APP_ENV=production \
    APP_DEBUG=false \
    LOG_CHANNEL=stderr \
    SERVER_HOST=0.0.0.0 \
    SERVER_PORT=8000
EXPOSE 8000
ENTRYPOINT ["./app"]
