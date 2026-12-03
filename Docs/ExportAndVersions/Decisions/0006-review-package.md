# 0006 · The review package is a deterministic zip built by the `zip` crate, checked before it is written

**Status:** Agreed · **Work items:** T-013 · **Spec:** `Docs/ExportAndVersions/Specs/2026-12-03-F4-export-and-versions.md` D15, D16, D17, D18

- **Dependency.** `zip = "=2.6.1"` with `default-features = false, features = ["deflate"]`. It pulls `crc32fast`, `flate2`,
  `indexmap`, `memchr` and `zopfli`. No network, encryption or time features. Pinned exactly, because the bytes of a
  package depend on the compressor. A newer major (9.x) exists and was not tried.
- **Layout.** `manifest.json`, `instructions.md` (the previewed prompt, byte for byte), `sources/<relative_path>` (the
  snapshot bytes of each included version) and `metadata/annotations.json` (the included comments as stored).
- **Manifest.** `ExportManifest` gained `scope` (`document`, `selected`, `project`) and `partial`. Both default (`project`,
  `false`) when missing, so a manifest without them still reads. Line numbers are written only for a comment that resolves
  to one place now.
- **Deterministic.** Entries are written in sorted path order with a fixed time (1980-01-01) and mode `0644`. The manifest's
  `created_at` is the time the export was first recorded, so saving it again gives the same bytes.
- **Limits and names.** Each entry name passes `validate_relative` (no `/`, `\`, `..`, leading dot, control characters).
  A source over 10 MiB, the sources together over 100 MiB, or a zip over 100 MiB fail `too_large`.
- **Checked before it is written.** The zip is built in memory, then opened again: the manifest must parse and equal the
  export, `instructions.md` must equal the prompt, no extra files may exist, and each source must match its manifest
  hash and the snapshot on disk. Only then does `write_atomic` put it in place. Any failure writes nothing. The manifest is
  checked by its typed parse. The JSON Schema is generated from the same types, and `schema_drift` keeps it current, so
  no schema validator crate was added.
- **Where it goes.** `save_package` takes its path from the native save dialog only. A cancelled dialog returns `None`,
  writes nothing and records nothing. The record (format `package`) is written after the file, with
  `relative_output_path` set when the file is inside the project. If the same export was already recorded (for
  example copied earlier), that record is kept and its output path stays as it was.

## Why

A package is what an LLM tool or a person unpacks, so it must say exactly what the app showed, and a bad one must never reach
disk. Checking from the bytes about to be written, not from the inputs, catches a bug in the writer itself.

## Consequences

- Two checks in the verifier (the `instructions.md` equality and the file count) guard the writer against itself and
  have no test that can make them fail without changing the writer.
- The app does not read packages back in F4. Import takes a plain Markdown file.
