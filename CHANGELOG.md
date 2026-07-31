# Changelog

## Unreleased — 0.1.0 development build

- Defined the WireType v1 sound-initial plus readable-shape encoding.
- Built SQLite v4 and WTD v1 from 9,565 characters and 348,974 jieba entries.
- Added word-level polyphone handling, simplified/traditional filtering, proper-name layering, `u` wildcard matching, aliases, and explanations.
- Added conservative manual-segment pronunciation propagation, fixing compounds such as `长江大桥` while blocking ambiguous/no-op segments, plus a full affected-word audit.
- Finalized the technical `wiretype-v1` scheme identifier across phrase codes and the golden corpus.
- Implemented the shared Rust query engine, input state machine, user learning, settings, diagnostics, and stable C ABI.
- Implemented macOS InputMethodKit and Windows TSF shells with native settings and user-dictionary management.
- Added macOS universal builds, immutable app install/rollback, dictionary update/rollback, and Developer ID/notary release tooling.
- Added Windows x64/ARM64 packages, immutable versions, repair/rollback, Authenticode signing, packaging, and SHA-256 tooling.
- Added interactive user-code migration and privacy-preserving diagnostic exports on both platforms.
- Added a SQLite-checked human-evaluation baseline with 30 structural characters and 30 common two-to-four-character words.
- Made XLSX export byte-for-byte reproducible by fixing workbook metadata time and added a determinism regression test.
- Added reproducible macOS and Windows development ZIP packaging; the macOS archive rejects AppleDouble metadata and verifies its extracted code signature.
- Added Python/Rust/golden/parity tests, two C ABI smoke programs, fuzz targets, sanitizer/Miri jobs, and cross-platform CI definitions.

The CI and scheduled fuzz workflows are defined but have not yet completed on GitHub Actions; local fuzz/Miri/TSan attempts remain blocked by crates.io DNS or missing downloads. This is not a WireType 1.0 release. macOS physical-keyboard/application testing, Windows VM/real-machine testing, formal signing/notarization, human evaluation, and final data-license review remain release gates.
