# Contributing to Abrial

Start with the [local setup](README.md) and the [code of conduct](CODE_OF_CONDUCT.md). Keep changes focused and add regression coverage when behavior changes.

## Checks from the repository root

Use Rust 1.96.1 and Node.js 24. Install frontend dependencies with `npm --prefix frontend ci`.

```sh
cargo fmt --manifest-path backend/Cargo.toml -- --check
cargo clippy --locked --all-targets --manifest-path backend/Cargo.toml -- -D warnings
cargo test --locked --manifest-path backend/Cargo.toml
npm --prefix frontend run lint
npm --prefix frontend test
npm --prefix frontend run build
node docs/tools/check-docs.mjs
```

For the database integration suite, point `TEST_DATABASE_URL` at a disposable PostgreSQL 15 database whose test role can create schemas and install the two extensions. Include ignored tests explicitly.

```sh
cargo test --locked --manifest-path backend/Cargo.toml -- --include-ignored
```

## Check a clean startup

Start the stack from a fresh clone using the [README](README.md). Set `ABRIAL_BASE_URL` to the UI origin (default `http://localhost:3000`) and `ABRIAL_API_KEY` to a valid local test account token. Run the HTTP example, then the end-to-end browser test. The tests create their own knowledge bases. Use a disposable database for this run.

```sh
node docs/tools/api-example.mjs
npm --prefix frontend ci
cd frontend
npx --no-install playwright install chromium
npm run test:e2e
```

The CI clean-start job builds both containers, waits for health, exercises the API through the frontend proxy, restarts the backend, and runs the Chromium workflow. Technical and operational examples should use the current API. Keep research, historical documents and forecasts identifiable as such.
