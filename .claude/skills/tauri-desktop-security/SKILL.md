---
name: tauri-desktop-security
description: Use when adding Tauri commands, plugins, capabilities, CSP changes, file access, or export paths in apps/desktop.
---

# Tauri desktop security

## Procedure
1. Prefer a Rust command over a JS plugin. Do not add `fs`, `shell`, `http` or
   `opener` plugins without a written threat review in `docs/SECURITY_MODEL.md`.
2. Paths reaching Rust must come from a native dialog or a drop event. Commands
   read with `plandiff_import` limits; never `std::fs::read` untrusted sizes.
3. Long work runs in `spawn_blocking` with a `CancelToken`; emit stage events.
4. Return large binary data with `tauri::ipc::Response`, not base64 strings.
5. Keep CSP strict (`default-src 'self'`; images from `blob:`/`data:` only).
6. Exports: atomic write (temp + rename), CSV formula-injection guard.

## Failure modes
- Granting `fs:default` "temporarily" and shipping it.
- Mutating review state in the UI only, so exports diverge from what the user
  saw. Always mutate the Rust record and display the returned copy.

## Validation
`cargo build -p plandiff-desktop`; inspect `src-tauri/capabilities/default.json`;
`pnpm test`.

## References
Tauri 2 security docs (capabilities, CSP, isolation pattern).
