<div align="center">
  <img src="./docs/assets/tradequill-brand-mark.svg" width="132" alt="TradeQuill logo">

  <h1>TradeQuill</h1>

  <p>
    A local-first desktop workspace for individual foreign trade professionals on Windows and macOS.<br>
    Organize customer records, business follow-ups, and local data in one place.
  </p>

  <p>
    <a href="#current-scope">Scope</a> ·
    <a href="#development-environment">Quick start</a> ·
    <a href="#project-structure">Structure</a> ·
    <a href="#local-data">Local data</a> ·
    <a href="#security-and-extension-boundaries">Security</a> ·
    <a href="DESIGN.md">Design</a> ·
    <a href="CONTRIBUTING.md">Contributing</a> ·
    <a href="CHANGELOG.md">Changelog</a> ·
    <a href="#license">License</a>
  </p>

  <p>
    <a href="LICENSE"><img src="https://img.shields.io/badge/LICENSE-APACHE%202.0-06b6d4?style=for-the-badge&amp;labelColor=525252" alt="License: Apache 2.0"></a>
    <img src="https://img.shields.io/badge/VERSION-0.0.1-0284c7?style=for-the-badge&amp;labelColor=525252" alt="Version: 0.0.1">
    <img src="https://img.shields.io/badge/STATUS-IN%20DEVELOPMENT-16a34a?style=for-the-badge&amp;labelColor=525252" alt="Status: In development">
  </p>
  <p>
    <img src="https://img.shields.io/badge/DESKTOP-macOS%20%7C%20Windows-a3aab8?style=for-the-badge&amp;labelColor=525252" alt="Desktop platforms: macOS and Windows">
    <img src="https://img.shields.io/badge/STACK-Tauri%20%7C%20React-06b6d4?style=for-the-badge&amp;labelColor=525252" alt="Stack: Tauri and React">
    <img src="https://img.shields.io/badge/DATA-Local%20%7C%20SQLite-6366f1?style=for-the-badge&amp;labelColor=525252" alt="Data: Local SQLite">
  </p>

  <p>
    <a href="README.md"><code>简体中文</code></a> · <strong>English</strong>
  </p>
</div>

## Current scope

TradeQuill now provides its first complete local workflow: customer records, inquiry capture with four-dimensional combined filtering, quote history, sample progress history, follow-up calendar, today/overdue lists, and a daily system reminder. The detailed behavior is documented in [the customer workflow](docs/customer-workflow.md) (Chinese). Product records and the lightweight knowledge library add parameters, MOQ, lead time, text/FAQ entries, previewed TXT/Markdown/text-PDF imports, local search, and version management. See [the catalog workflow](docs/catalog-workflow.md) (Chinese). Answer drafts let users find local sources for explicitly selected products, quote original text, optionally review and send selected excerpts for a model preview, then edit and save locally. See [source and draft rules](docs/knowledge-answers.md) (Chinese).

Data management provides full backup creation, verification, and whole-workspace restore; CSV / Excel import and export are not implemented. The first version does not integrate AI, cloud synchronization, telemetry, or remote fonts, and it requires no database server. The app does not run in the background after it is fully closed, so reminders are recalculated when it is opened again.

Suppliers, structured quotations/PDF, orders, cost/profit calculations and period reports share the product catalog. See [commerce workflow](docs/commerce-workflow.md).

Later-version settings provide optional model configuration for DeepSeek, ChatGPT (OpenAI) and Claude (Anthropic), each with its own key and a model picked from the vendor's list, and a separately enabled Brave Search API connection test. Both are off by default; credentials stay in the OS credential store. Search testing sends a fixed public query and displays actual source summaries without fetching result pages. Knowledge Q&A can optionally send reviewed excerpts to the configured model for a citation-checked preview; users explicitly adopt, edit and save it. Real-model effects remain unverified. Competitor reports can likewise ask the model to draft a difference summary from saved cells, with every point citing cells and numbers checked against them. Lead search can optionally fill its conditions from a plain-language request (verbatim words only; the platform still builds the query, and real-model effects are unverified). Evaluated leads can also get a model-drafted verification brief from their saved search snippets (verbatim quotes, no scores), stored apart from the manual note when adopted. Real-model effects of the brief remain unverified. Competitor cells can cite public search snippets as evidence (the user reviews the query; search itself never opens pages). A separate, default-off page-reading setting lets users explicitly fetch one public HTTPS page for competitor evidence, retain its plain text locally, and select exact excerpts to cite. It sends no report, price, customer data, cookies or credentials; it checks and pins public DNS addresses, does not use system or environment proxies, and follows only the same host (allowing a `www.` prefix difference), up to 3 redirects, 1 MiB and 20 seconds. A public example page was read, cited, saved and reopened in the macOS app; real competitor materials, real Brave searches and Windows native UI remain unverified. See [page-reading acceptance](docs/validation/issue25-page-reading.md) (Chinese). See [AI and search settings](docs/ai-settings.md) (Chinese) for data flows and limits.

The Amazon ops sidebar has an "Agent 与数据源" (Agents & data sources) page that registers external Agents (Claude Code, Codex, DeepSeek Harness) against a local MCP service that listens on 127.0.0.1 only and currently exposes just `whoami`, with copy-only configuration snippets, plus a SellerSprite MCP credential and connection test. Real client connections await desktop acceptance. See [Agent access](docs/agent-access.md) (Chinese).

## Development environment

- Node.js 22.12+ (Node.js 22 LTS recommended) and pnpm 11.19.0.
- Rust stable with rustfmt and clippy.
- macOS: Xcode Command Line Tools (`xcode-select --install`).
- Windows: Microsoft C++ Build Tools (Desktop development with C++) and WebView2.
- Native builds on each platform: build Windows installers on Windows and macOS bundles on macOS.
- Cross-platform remote packaging requires an authenticated [GitHub CLI](https://cli.github.com/) (`gh auth login`).

See the [Tauri prerequisites](https://v2.tauri.app/start/prerequisites/) for details.

```sh
pnpm install --frozen-lockfile
pnpm desktop:dev
```

`pnpm dev` is only for previewing the interface during development and explicitly reports that it cannot connect to the desktop database. The product is a Tauri desktop application, not a deployed website.

## Common commands

```sh
pnpm typecheck
pnpm format:check
pnpm build
cargo fmt --manifest-path src-tauri/Cargo.toml --check
pnpm check:rust
pnpm desktop:build
pnpm desktop:build:all
```

`pnpm desktop:build` builds for the current platform and writes bundles under `src-tauri/target/release/bundle/` by default. When you pass `--target <target>`, bundles are written under `src-tauri/target/<target>/release/bundle/`. `pnpm desktop:build:all` triggers the [GitHub Actions packaging workflow](.github/workflows/package.yml), which builds Windows x64, macOS Apple Silicon, and macOS Intel packages in parallel. The command waits for completion and downloads every artifact into `release/<run-id>/`. The current branch must already exist on GitHub.

Remote packages are intended for development validation: Windows packages are unsigned, macOS packages use ad-hoc signing without notarization, and automatic updates or online publishing are not configured.

The Tauri Rust core and frontend API are pinned to the 2.11 series; transitive dependencies are recorded in `Cargo.lock`. When upgrading, validate Tauri core/runtime/macros/build/codegen/utils together. Do not delete the lockfile or upgrade just one of these packages in isolation.

To add shadcn components:

```sh
pnpm exec shadcn add input dialog table
```

## Project structure

- `src/App.tsx`: desktop navigation, home screen, business state loading, and settings.
- `src/components/business/`: customer cards, inquiry/quote/sample forms, follow-up lists, and calendar UI.
- `src/components/catalog/`: product records, knowledge import previews, versions, local search, and manual answer drafts.
- `src-tauri/src/catalog.rs`: product/document validation, bounded PDF parsing, managed copies, and versions.
- `src/components/ui/`: shadcn component source code, maintained as needed for the project.
- `src/hooks/`: interface state logic.
- `src/lib/workspace.ts` and `src/lib/business.ts`: typed Tauri IPC boundaries; browser previews do not simulate a successful database connection.
- `src-tauri/src/storage.rs`: application directory, transactional SQLite migrations, business validation, and persistence.
- `src-tauri/src/storage/commerce/`: catalogs, quotation revisions, orders, fixed-point calculations and reports.
- `src-tauri/src/quote_pdf.rs`: offline bilingual PDF generation from saved snapshots.
- `src-tauri/amazon-ops/`: local storage and audit log for the Amazon operations module.
- `src-tauri/src/lib.rs`: asynchronous desktop commands, with disk operations handled by the blocking task pool.
- `.github/workflows/package.yml`: matrix builds and artifact uploads for Windows/macOS installers.
- `scripts/build-desktop-all.mjs`: triggers remote packaging, waits for completion, and downloads every artifact.
- `docs/bootstrap.md`: foundation scope and acceptance criteria (in Chinese).

## Local data

Tauri uses the `com.tradequill.desktop` identifier to determine the application data directory. The settings page displays the actual paths:

- macOS: `~/Library/Application Support/com.tradequill.desktop/`.
- Windows: `%APPDATA%/com.tradequill.desktop/`.

The directory contains `tradequill.sqlite3`, `attachments/`, and the `safety-backups/` folder created when a database is loaded (unencrypted full `.tqbackup` copies of the previous data; the newest three are kept). Schema 13 preserves customers, inquiries, quotes, sample progress, follow-up tasks, and daily reminder records, and includes product records, the lightweight knowledge library, suppliers, quotation versions, orders and cost history, independently saved answers and citations, competitor reports, leads, evaluations, human reviews, model verification briefs and customer links. Competitor search summaries and explicitly read page-text snapshots stay on this computer too. Amazon operations tables hold tasks, evidence, metrics, parameters, calculations and audit records but are not yet used by a UI; see [local operations storage](docs/amazon-ops-storage.md). Original document copies, extracted text, and versions are stored in SQLite; revisions share unchanged content, so metadata edits do not duplicate content storage. Deletion transactionally clears only unreferenced content. See the [content storage and migration rules](docs/knowledge-content-storage.md) (Chinese). Migrations use transactions and `PRAGMA user_version`; data with a schema version newer than the application supports is rejected rather than overwritten or downgraded. Restarting the application does not clear existing data. The database currently has no application-level encryption.

Theme preferences stay in the local WebView's localStorage and are excluded from backups. Business data is accessed in SQLite only through Rust. A full `.tqbackup` archive includes the database and `attachments/`, covering customers, transactions, source documents, versions, and reminder deduplication records. System keychain secrets are excluded. CSV / Excel exports cannot replace a full backup.

In **Data management**:

- **Create backup**: choose a destination outside the application data directory in the native save dialog. The file name, size, schema, and creation time appear after writing and verification succeed. Backups are unencrypted and contain all customer and business information; store them in a trusted location.
- **Verify backup file**: choose a `.tqbackup` to check integrity, its manifest, and database compatibility without replacing local data.
- **Restore from backup**: review the creation time, source platform, schema, and source/current record counts. Explicitly confirming **Replace with this backup** first creates and verifies a safety backup, then replaces the entire local database and attachments without merging. Older schemas migrate in staging; newer schemas are refused with upgrade guidance. Cancelling a picker or the confirmation does not replace data.

Business navigation and editing entry points pause during backup operations. A successful restore reconnects and reloads workspace data without restarting. If that read fails, retry the connection without repeating the restore. Errors preserve native recovery details and the safety backup name when supplied. Settings shows the actual safety backup directory, interrupted-operation notices, and any `.restore-previous/` orphan copy; deleting that copy requires explicit confirmation. The newest three safety backups are kept. Scheduled backups and backup encryption are not provided. See the [implementation spec](docs/backup-restore.md) and [validation record](docs/validation.md) (Chinese) for boundaries, actual platform evidence, and outstanding checks.

To hand data over, the sender first quits TradeQuill completely and then copies `tradequill.sqlite3` to the project root or the NAS, so the copy is never taken mid-write. The receiver uses **Load database file** on the settings page and picks that file. The app first copies the selected file byte for byte into a local staging folder (refusing it if unfinished `-journal`/`-wal` sidecars sit next to it) and runs the integrity, TradeQuill marker, and schema version checks and the migration only on that local copy; SQLite never opens the shared file. It writes and verifies a safety backup of the local data first, then swaps the database and attachments folder in with journaled renames; a failed swap rolls back to the original data. If rollback cannot finish, data access stops until restart recovery. An interrupted swap is rolled back on the next start with a notice. Business navigation is paused while loading and reconnecting; concurrent business commands are asked to retry. Select a database copy outside the application data directory. The selected file is never modified or synchronized automatically; later changes on the other side require loading again.

## Security and extension boundaries

The production CSP permits only local resources and Tauri IPC. The frontend is not granted arbitrary file access or SQL execution permissions. Future business modules should expose capabilities through explicit Rust commands, without allowing arbitrary SQL or arbitrary file path access from the interface.

The project is hosted at [Bald-M/TRADEQUILL](https://github.com/Bald-M/TRADEQUILL) with cross-platform checks and installer packaging workflows. Release signing, validation on Windows hardware, and production distribution still require further work.

## Contributing

See the [contribution guide](CONTRIBUTING.md) (in Chinese) for the development workflow, validation requirements, and bug reporting guidance.

## License

Licensed under the [Apache License 2.0](LICENSE).
