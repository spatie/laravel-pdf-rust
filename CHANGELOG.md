# Changelog

## 0.1.9 - 2026-12-21

- Put the Cloudflare driver's page size style inside the document head without changing scripts or comments, so a custom paper size no longer puts standards-mode documents into quirks mode.
- Bypass cache reads and writes when a PDF's cache lifetime is zero or its configured deadline is in the past.

## 0.1.8 - Unreleased

- Require Package Tools >=0.1.10, <1.0 and use `PdfConfig` as the package identity to keep nested package providers distinct. The public return type remains `impl ServiceProvider`.
- Require Laravel Rust >=0.3.0, <1.0 and test 0.3, 0.4 and the latest release.

## 0.1.7 - 2026-12-17

- Upgrade HTTP transports to reqwest 0.13 and refresh dependencies.
- Test Laravel Rust 0.4 explicitly alongside 0.1, 0.2, 0.3, and the latest release.

## 0.1.6 - 2026-12-14

- Add Gotenberg LibreOffice conversion for Office documents, with validated options and the existing HTTP safeguards.
- Report timeouts while reading HTTP response bodies as `Error::Timeout`.
- Upgrade lopdf from 0.47 to 0.48. The public `Error::Pdf` variant now wraps `lopdf::Error` from 0.48.

## 0.1.5 - 2026-12-09

- Fix cache deadlines on Laravel Rust 0.3 without raising the minimum supported Laravel version.

## 0.1.4 - 2026-12-07

- Require serde_json 1.0.157 or later to address RUSTSEC-2026-0649 and RUSTSEC-2026-0650.

## 0.1.3 - Unreleased

- Allow Laravel Rust and package-tools releases below 1.0 while retaining the existing minimum versions.
- Add lowest/latest Laravel Rust compatibility checks and refresh the yanked pin-project-lite lockfile dependency.

## 0.1.2

- Preserve generated keys and in-memory defaults in native test applications and executable guide fixtures.
- Clarify provider registration and application-owned resources in the README and testing guide.
- Runtime behavior and the public API are unchanged.

## 0.1.1 - 2026-12-01

- Add `cache_until_timestamp` for native Laravel deadlines and make existing `cache_until(SystemTime)` respect the application clock.
- Let applications choose their view engine instead of enabling MiniJinja transitively. Applications rendering `.html` views must enable Laravel's `minijinja` feature themselves.
- Cover frozen-clock cache boundaries and document engine selection and native deadlines.

## 0.1.0

- Update the pinned package-tools revision to `f6bd3392` and regenerate the lockfile.
- Document the public API and enforce missing-docs, Debug, and selected pedantic Clippy lints.
- Split document models, errors, generation, and queue dispatch into focused modules.
- Return typed HTTP status, output limit, invalid output, process exit, and blocking-task errors instead of backend strings.
- Omit credentials, browser environment, and bridge settings from Debug output.
- Keep provider Chrome and WeasyPrint timeouts consistent with their standalone 30-second defaults.
- Skip automatic cache fingerprinting when caching is disabled or an explicit key is supplied.
- Discover guide doctests recursively and replace the fixed upstream documentation inventory with guide validation.
- Rename the Cargo package to `spatie-laravel-pdf`, retaining the `spatie_pdf` import.
- Register `service_provider(factory)` with package tools and environment-backed `PdfConfig` settings.
- Configure automatic caching, named stores, prefixes, lifetimes, and built-in driver selection through the framework's typed config.
- Select application-owned native generation jobs with their queue, retry, timeout, and failure options. Dispatch with `enqueue`, `on_queue`, and `on_connection`.
- Decrypt through the factory's custom encrypter for both bytes and files.
- Save browser screenshots as PNG files on local paths, storage disks, and queued jobs.
- Honor the builder's default Letter paper size in the DOMPDF bridge.
- HTTP renderer response limits accept `u64::MAX` without overflowing.
- Initial Rust package based on spatie/laravel-pdf v2's builder, drivers, output, caching, encryption, queue, and testing contracts.
- Native framework integration for view rendering, PDF responses, attachments, cache expiry, queues, and storage disks.
