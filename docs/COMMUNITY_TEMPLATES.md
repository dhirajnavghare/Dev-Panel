# Community Templates Library

All curated templates in `templates/` are automatically validated by `crates/devpanel-core/tests/excellence_and_templates.rs` during `cargo test`.

## Available Packs

- **[templates/services/infrastructure.toml](../templates/services/infrastructure.toml)**: MySQL, PostgreSQL 16, Redis, MongoDB Community, RabbitMQ, Mailpit (Homebrew LaunchAgents), plus read-only external probes for Elasticsearch and MinIO.
- **[templates/detectors/community_stacks.toml](../templates/detectors/community_stacks.toml)**: Astro, SvelteKit, Django, FastAPI (`uvicorn`), Go, and Ruby on Rails.
- **[templates/actions/common_workflows.toml](../templates/actions/common_workflows.toml)**: Laravel Pint (check), Maven Verify, Cargo Clippy (strict), TypeScript Check (`pnpm`), and Docker Compose Status (`ps`).
- **[templates/profiles/starter_profiles.toml](../templates/profiles/starter_profiles.toml)**: Fullstack Web, Backend Only, and Microservices & Queues starter profiles.

## How to Use a Template

Copy the relevant `[[services]]`, `[[detectors]]`, `[[actions]]`, or `[[profiles]]` entries into `~/.config/devpanel/` (matching file name), then click **Settings → Reload TOML Config**.

## Safety Rules for Template PRs

- Declare `schema_version = 1`.
- Bind network ports to `127.0.0.1` only (never `0.0.0.0`).
- Set `approved = false` on every action — DevPanel never trusts community commands blindly.
- Never include `sudo`, destructive deletions, or remote pipe-to-shell commands.
- Verify `cargo test -p devpanel-core --test excellence_and_templates` passes.
