// SPDX-License-Identifier: AGPL-3.0-or-later
//! Demandes de capture : raccourci global, ligne de commande (`kliche --zone`), message d'une autre instance.
//!
//! Ligne de commande (à lier à un raccourci du bureau sous Wayland, où une appli ne peut pas réserver une
//! touche globale) :
//! `kliche --zone`, `kliche --fenetre` (ou `--window`), `kliche --ecran` (ou `--screen`), `kliche --meme-zone`
//! (ou `--same-area`), `kliche` seul = ouvrir la fenêtre principale.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Demande {
    Zone,
    Fenetre,
    Ecran,
    MemeZone,
    /// Montrer la fenêtre principale.
    Ouvrir,
}

impl Demande {
    /// Mot échangé entre instances (une ligne).
    pub fn mot(self) -> &'static str {
        match self {
            Demande::Zone => "zone",
            Demande::Fenetre => "fenetre",
            Demande::Ecran => "ecran",
            Demande::MemeZone => "meme-zone",
            Demande::Ouvrir => "ouvrir",
        }
    }

    pub fn depuis_mot(m: &str) -> Option<Demande> {
        Some(match m.trim() {
            "zone" => Demande::Zone,
            "fenetre" => Demande::Fenetre,
            "ecran" => Demande::Ecran,
            "meme-zone" => Demande::MemeZone,
            "ouvrir" => Demande::Ouvrir,
            _ => return None,
        })
    }
}

/// Résultat de la lecture de la ligne de commande.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Commande {
    Lancer(Demande),
    Aide,
    Version,
    Erreur(String),
}

pub fn lire_arguments<I: IntoIterator<Item = String>>(args: I) -> Commande {
    let mut d = Demande::Ouvrir;
    for a in args {
        d = match a.as_str() {
            "--zone" | "--area" => Demande::Zone,
            "--fenetre" | "--window" => Demande::Fenetre,
            "--ecran" | "--screen" => Demande::Ecran,
            "--meme-zone" | "--same-area" => Demande::MemeZone,
            "-h" | "--help" | "--aide" => return Commande::Aide,
            "-V" | "--version" => return Commande::Version,
            autre => return Commande::Erreur(autre.chars().take(80).collect()),
        };
    }
    Commande::Lancer(d)
}

pub fn aide(en: bool) -> &'static str {
    if en {
        "kliche — fast screenshots\n\nUsage: kliche [--area | --window | --screen | --same-area]\n\n  --area       select an area\n  --window     pick a window\n  --screen     the screen under the pointer\n  --same-area  the last area again\n  --version    print the version\n\nWithout option: open kliche. If kliche is already running, the request is sent to it.\n"
    } else {
        "kliche — capture d'écran rapide\n\nUsage : kliche [--zone | --fenetre | --ecran | --meme-zone]\n\n  --zone       choisir une zone\n  --fenetre    choisir une fenêtre\n  --ecran      l'écran sous le pointeur\n  --meme-zone  la dernière zone, à nouveau\n  --version    afficher la version\n\nSans option : ouvre kliche. Si kliche tourne déjà, la demande lui est transmise.\n"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn a(v: &[&str]) -> Commande {
        lire_arguments(v.iter().map(|s| s.to_string()))
    }

    #[test]
    fn arguments() {
        assert_eq!(a(&[]), Commande::Lancer(Demande::Ouvrir));
        assert_eq!(a(&["--zone"]), Commande::Lancer(Demande::Zone));
        assert_eq!(a(&["--window"]), Commande::Lancer(Demande::Fenetre));
        assert_eq!(a(&["--screen"]), Commande::Lancer(Demande::Ecran));
        assert_eq!(a(&["--same-area"]), Commande::Lancer(Demande::MemeZone));
        assert_eq!(a(&["--aide"]), Commande::Aide);
        assert_eq!(a(&["-V"]), Commande::Version);
        assert!(matches!(a(&["--x"]), Commande::Erreur(_)));
    }

    #[test]
    fn mots() {
        for d in [Demande::Zone, Demande::Fenetre, Demande::Ecran, Demande::MemeZone, Demande::Ouvrir] {
            assert_eq!(Demande::depuis_mot(d.mot()), Some(d));
        }
        assert_eq!(Demande::depuis_mot("rm -rf"), None);
    }
}
