<h1>
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/logo/kliche-logo-sombre.svg">
    <img alt="kliche" src="docs/logo/kliche-logo-clair.svg" height="64">
  </picture>
</h1>

**by [Komavil](https://komavil.eu)** · [GitHub](https://github.com/komavil) · [YouTube](https://www.youtube.com/@komavil)

**Screenshots in one shortcut**, with annotations and automatic masking of private data. For Windows and Linux. Alpha version.

[Français](README.fr.md)

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/captures/procedure-en-dark.png">
  <img alt="Procedure mode" src="docs/captures/procedure-en-dark.png">
</picture>

## Download

[Latest version](https://github.com/komavil/kliche/releases/latest)

| System | File |
|---|---|
| Windows 10/11 | `kliche-<version>-windows-x64-setup.exe` |
| Windows, portable | `kliche-<version>-windows-x64-portable.zip` |
| Debian 12+, Ubuntu 24.04+ (PC) | `kliche_<version>_amd64.deb` |
| Raspberry Pi OS 12+ (64-bit) | `kliche_<version>_arm64.deb` |

The programs are not signed yet: Windows may ask you to confirm the first start.

## Features

- **Capture**: area, window, screen or same area again
- **Clipboard and PNG**: at once, no dialog
- **Annotations**: arrow, frame, numbered steps, text, blur, band
- **Masking**: IP addresses, e-mails, tokens, passwords, your own words; check the result before sharing
- **History**: with search in the text of the captures
- **Procedure**: captures turned into numbered steps, Markdown or HTML
- **Updates**: in one click, only if you agree
- **Portable version**: runs from a USB key
- **Theme**: light or dark
- **Languages**: English, French

## Shortcuts on Wayland

Bind these commands in your desktop settings: `kliche --area`, `--window`, `--screen`, `--same-area`.

## Build

```text
scripts/package.sh
```

## License

[AGPL-3.0-or-later](LICENSE) — Gregory Roche and Claude Code. OCR models: CC-BY-SA-4.0.

> **Artificial intelligence is amazing — don't trust it.** Written with the help of an AI: check your backups 😊
