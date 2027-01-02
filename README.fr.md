<h1>
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/logo/kliche-logo-sombre.svg">
    <img alt="kliche" src="docs/logo/kliche-logo-clair.svg" height="64">
  </picture>
</h1>

**by [Komavil](https://komavil.eu)** · [GitHub](https://github.com/komavil) · [YouTube](https://www.youtube.com/@komavil)

**La capture d'écran en un raccourci**, avec annotations et masquage automatique des données privées. Pour Windows et Linux.
Version alpha.

[English](README.md)

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/captures/procedure-fr-dark.png">
  <img alt="Mode procédure" src="docs/captures/procedure-fr-dark.png">
</picture>

## Téléchargement

[Dernière version](https://github.com/komavil/kliche/releases/latest)

| Système | Fichier |
|---|---|
| Windows 10/11 | `kliche-<version>-windows-x64-setup.exe` |
| Windows, portable | `kliche-<version>-windows-x64-portable.zip` |
| Debian 12+, Ubuntu 24.04+ (PC) | `kliche_<version>_amd64.deb` |
| Raspberry Pi OS 12+ (64 bits) | `kliche_<version>_arm64.deb` |

Les programmes ne sont pas encore signés : Windows peut demander une confirmation au premier lancement.

## Fonctions

- **Capture** : zone, fenêtre, écran ou même zone
- **Presse-papiers et PNG** : aussitôt, sans dialogue
- **Annotations** : flèche, cadre, étapes numérotées, texte, flou, bandeau
- **Masquage** : adresses IP, e-mails, jetons, mots de passe, vos propres mots ; vérifiez avant de partager
- **Historique** : avec recherche dans le texte des captures
- **Procédure** : captures en étapes numérotées, Markdown ou HTML
- **Mises à jour** : en un clic, seulement si vous acceptez
- **Version portable** : se lance depuis une clé USB
- **Thème** : clair ou sombre
- **Langues** : français, anglais

## Raccourcis sous Wayland

Associez ces commandes dans les réglages de votre bureau : `kliche --zone`, `--fenetre`, `--ecran`, `--meme-zone`.

## Construction

```text
scripts/package.sh
```

## Licence

[AGPL-3.0-or-later](LICENSE) — Gregory Roche et Claude Code. Modèles OCR : CC-BY-SA-4.0.

> **L'intelligence artificielle, c'est génial, ne lui faites pas confiance.** Écrit avec l'aide d'une IA : vérifiez vos sauvegardes 😊
