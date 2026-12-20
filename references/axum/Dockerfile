# syntax=docker/dockerfile:1
#
# One image runs every process of the application; choose one with the command:
#   (none)            the web server, on port 8000
#   queue:work        a queue worker (outbox relay, consumers, emails)
#   schedule:work     the scheduler (outbox:relay every minute, outbox:prune daily)
#   migrate --force   the migrations, once per deploy before the new version serves
# Configure it with environment variables (see .env.example); the image holds no secrets.
# The frontend build rides in the image under public/build, served by the
# Axum edge itself: no Node process runs in production (no SSR yet). An
# API-only project has no frontend: `cleanstack new --api` drops the blocks
# between the web markers below, and the image builds without Node.

# cleanstack:web:start
FROM node:24-bookworm-slim AS assets
WORKDIR /app
COPY package.json package-lock.json ./
RUN npm ci
COPY vite.config.ts tsconfig.json ./
COPY resources resources
COPY public public
RUN npm run build

# cleanstack:web:end
FROM rust:1-bookworm AS binary
WORKDIR /app
COPY . .
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/app/target \
    cargo build --release --locked \
    && cp target/release/axum-clean /usr/local/bin/app

FROM debian:bookworm-slim
RUN apt-get update \
    && apt-get install --yes --no-install-recommends ca-certificates \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --system --home-dir /app app
WORKDIR /app
COPY --from=binary /usr/local/bin/app ./app
# cleanstack:web:start
COPY --from=assets /app/public public
# cleanstack:web:end
USER app
ENV APP_ENV=production \
    APP_ADDR=0.0.0.0:8000
EXPOSE 8000
ENTRYPOINT ["./app"]
