# Abrial

Abrial stores knowledge bases and attributed facts in PostgreSQL. The Rust API and React client support private and public bases, fact editing, text search, a graph of saved facts, and a history of changes. Each fact records an entity, a property, a JSON value, a user-supplied confidence score and an optional source.

## Run locally with Docker Compose

Install Docker with Compose v2 (including `up --wait`). From the repository root, create a local configuration and start the application.

```sh
node scripts/init-env.mjs
docker compose up --build --wait
```

The first command uses Node.js to generate a random database password and a personal API token in the ignored `.env` file. It preserves an existing file. With Docker alone, copy [.env.example](.env.example) to `.env`, set a random URL-safe database password and set `ABRIAL_API_KEYS` to a user name, a colon and an independently generated token of at least 32 printable ASCII characters. A 64-character random hexadecimal string works for each secret.

Open [the web interface](http://localhost:3000). Copy the **token after `local:`** from the generated `.env` into the access-key field. Create a private knowledge base, add a fact with its source, then search for part of its entity, property or value. Open its history to see the recorded author and changes. The graph reflects facts in the selected base. A second account can read a public base, while private bases require an explicit grant.

The frontend proxies `/api/v1` to the backend. [API readiness](http://localhost:8000/api/v1/health) also works directly. Both published ports bind to loopback. PostgreSQL stays on the Compose network. Set `FRONTEND_PORT` or `BACKEND_PORT` in `.env` if a port is already in use.

```sh
docker compose ps
docker compose logs backend
docker compose down
```

The named PostgreSQL volume keeps data across stops and rebuilds.

## Accounts and access

Set `ABRIAL_API_KEYS` to comma-separated `name:token` pairs. User names are stable identifiers for ownership, permissions and history. Generate a distinct token for each person. Rotating a token while keeping its name retains that user's grants. Apply configuration changes with `docker compose up -d backend`. An empty key list permits only anonymous reading of public data. A configured key authorizes creation of a base, and its creator receives administrator access to it.

Send the token in an `Authorization: Bearer` header for authenticated API calls. Keep the local environment file private. The supplied HTTP configuration is intended for loopback. A network deployment requires TLS in front of the service and a deployment-specific secret store.

## Migrations and existing installations

The API owns migrations and waits for PostgreSQL before serving traffic. Fresh databases receive the initial schema and its successors. On a database initialized by the earlier Compose entrypoint, the API checks the existing schema before adopting it into SQLx migration history. An unrecognized or partial schema requires operator review.

For an existing volume, **keep the original Compose project name, volume, database user and actual database password** when first starting the new version. Back up the database first. Changing the password in `.env` alone does not change the PostgreSQL role inside an existing volume. Use `\password abrial_dev` in an authenticated PostgreSQL session to rotate it, update `.env` with the matching URL-safe password, and recreate the backend. Avoid a volume reset during migration.

Private legacy bases with no assigned user stay private. A database operator can grant a known account access to one specific base. In `docker compose exec postgres psql -U abrial_dev -d abrial`, select the intended base and run the transaction with the correct identifiers.

```sql
SELECT id, name FROM knowledge_bases ORDER BY name, id;
\prompt 'Existing knowledge-base UUID: ' kb_id
\prompt 'Configured user name: ' account
BEGIN;
INSERT INTO permissions (kb_id, user_id, permission_level)
VALUES (:'kb_id'::uuid, :'account', 'admin')
ON CONFLICT (kb_id, user_id)
DO UPDATE SET permission_level = EXCLUDED.permission_level;
COMMIT;
```

Existing facts can have an unknown original author. Newly recorded events identify the acting account. Deleting a fact preserves its history for accounts allowed to read that base. History contains prior values. An operator must define retention and access policies appropriate to the data before storing sensitive information.

## Configuration and development

| Setting | Use |
| --- | --- |
| `POSTGRES_PASSWORD` | Required by Compose. Use a URL-safe random password. |
| `ABRIAL_API_KEYS` | Server-side mapping of account names to personal tokens. |
| `DATABASE_URL` | PostgreSQL connection for a native backend. Compose constructs it on its private network. |
| `API_HOST`, `API_PORT` | Backend listener. Compose sets its internal port to 8000. |
| `RUST_LOG` | Rust tracing filter. |
| `FRONTEND_PORT`, `BACKEND_PORT` | Published Compose ports, default 3000 and 8000. |
| `ABRIAL_DEV_API_TARGET` | Optional backend origin for the Vite dev/preview proxy. Defaults to `http://127.0.0.1:8000`. The browser always uses its own origin. |

For a native development run, install Rust 1.96.1, Node.js 24 and PostgreSQL 15 with the `uuid-ossp` and `pgcrypto` extensions available. Create an empty application database, supply its `DATABASE_URL`, and set `ABRIAL_API_KEYS` for writes. In one terminal run the backend from the repository root. In a second terminal run Vite. Its local development proxy targets the API on port 8000.

```sh
cargo run --locked --manifest-path backend/Cargo.toml
```

```sh
npm --prefix frontend ci
npm --prefix frontend run dev
```

See the URL printed by Vite. Use [the contribution guide](CONTRIBUTING.md) to run tests, including the PostgreSQL integration suite and the Chromium workflow.

## API and project materials

- [API examples](READY_TO_USE_CODE_EXAMPLES.md) and [executable JavaScript example](docs/tools/api-example.mjs).
- [Security controls and outstanding work](SECURITY_COMPLIANCE_CHECKLIST.md).
- [Price assumptions](PRICING_STRATEGY.md) and [financial projections](FINANCIAL_MODELS_DETAILED.md).
- [Research and proposed roadmap](docs/strategic_roadmap_2026-2029.md). Current search matches text. P2P replication, inference, morphology integration and formal compliance assessments are outside the implemented release.
- [Historical Abrial manual](abrial_doc-2006-12-17/doc/index.htm) and [original archive](abrial_doc-2006-12-17.zip). The legacy material credits Alexander Packin. The project has no documented license grant for that material. The [MIT license](LICENSE) describes the modern project.
