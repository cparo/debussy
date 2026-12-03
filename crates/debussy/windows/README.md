# Windows icon and version details

`build.rs` writes these into `debussy.exe`; on other systems it does nothing
([ADR-0219](../../../docs/adrs/0219-debussy-exe-gets-its-icon-and-version-details-from.md)).

- `resources.rs` makes the resource file. Its tests run with `cargo test -p debussy --test windows_exe`.
- `check_zip.ps1` checks a release zip, in CI and in the release workflow.
- `debussy.ico` is the project's own work, made from `crates/debussy_ui/assets/icons/debussy.svg`.

## How the icon was made

A throwaway program, not in the repository, drew the SVG with `resvg` 0.45.1, the version `iced`
uses. For each size it filled a square tile with the dark tone's `#333333`, then drew the logo on
it in the dark tone's `#FF8000`, centred and with its proportions kept.

| Sizes | Logo's width, of the tile | Corner radius, of 256 | Stored as |
|---|---|---|---|
| 16, 20, 24 | 94 % | 24 | 32-bit bitmap with a 1-bit mask |
| 32, 40, 48 | 88 % | 40 | 32-bit bitmap with a 1-bit mask |
| 64 | 82 % | 40 | 32-bit bitmap with a 1-bit mask |
| 256 | 82 % | 40 | PNG |

The 16 and 32 pixel images, 8 times as large, on a light and a dark taskbar:

![The two small sizes](icon-preview.png)
